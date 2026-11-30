//! What dibs stores about the things a member may be told of, read in batches inside one
//! transaction: the sweep that makes notifications and the sender that claims them decide from
//! these same facts, so a notification the sweep would withdraw is never sent.
//!
//! A member was shown a message when one of their sessions was delivered it, they read it, or they
//! acknowledged it. That is this module's own rule: a message read but not acknowledged counts as
//! shown here, while the inbox keeps pressing it until it is acknowledged.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use time::{Duration, OffsetDateTime};

use dibs_domain::delivery::DeliverySubject;
use dibs_domain::handle::Handle;
use dibs_domain::ids::{MemberId, MessageId, NotificationId};
use dibs_domain::message::Person;
use dibs_domain::notify::{
    EscalationFacts, MessageFacts, NoticeKind, NoticeLine, NotifySubject,
    escalation_notification_withdrawn, inbox_path, message_notification_withdrawn,
};

use crate::error::AppError;
use crate::records::{MemberRecord, NotificationRecord, RaisedMessage};
use crate::use_cases::acks::reached;
use crate::work::Work;

/// What the project holds that every decision about its notifications rests on: who is still a
/// member, as recipients are told from, when each member first confirmed a channel, which
/// escalations are open, and every member's handle.
pub(super) struct Scene {
    people: Vec<Person>,
    handles: BTreeMap<MemberId, Handle>,
    confirmed_since: BTreeMap<MemberId, OffsetDateTime>,
    open_escalations: BTreeSet<MessageId>,
}

impl Scene {
    /// Reads the scene of the transaction's project.
    pub(super) async fn load(work: &mut Work) -> Result<Self, AppError> {
        let project = work.project_id();
        let members = work.members(project).await?;
        let people = members
            .iter()
            .filter(|member| member.is_present())
            .map(|member| Person {
                member: member.id,
                role: member.role,
                joined_at: member.created_at,
            })
            .collect();
        let handles = members
            .into_iter()
            .map(|member: MemberRecord| (member.id, member.handle))
            .collect();
        let confirmed_since = work
            .members_confirmed_since(project)
            .await?
            .into_iter()
            .collect();
        let open_escalations = work
            .open_escalations(project)
            .await?
            .into_iter()
            .map(|open| open.message)
            .collect();
        Ok(Self {
            people,
            handles,
            confirmed_since,
            open_escalations,
        })
    }

    /// Whether the member is still in the project.
    pub(super) fn is_present(&self, member: MemberId) -> bool {
        self.people.iter().any(|person| person.member == member)
    }

    /// Every member still in the project with a confirmed channel, with when they first confirmed
    /// one, ordered by member.
    pub(super) fn confirmed(&self) -> impl Iterator<Item = (MemberId, OffsetDateTime)> + '_ {
        self.confirmed_since
            .iter()
            .filter(|(member, _)| self.is_present(**member))
            .map(|(member, since)| (*member, *since))
    }

    /// When the member first confirmed a channel; `None` while they have none.
    pub(super) fn confirmed_since(&self, member: MemberId) -> Option<OffsetDateTime> {
        self.confirmed_since.get(&member).copied()
    }

    /// The members a raised message reaches.
    pub(super) fn reached_by(&self, raised: &RaisedMessage) -> BTreeSet<MemberId> {
        reached(&raised.thread, &raised.message, &self.people)
    }

    /// Whether the escalation whose message this is waits for an arbiter.
    pub(super) fn escalation_open(&self, message: MessageId) -> bool {
        self.open_escalations.contains(&message)
    }

    /// The facts of a raised message, from `member`'s point of view.
    pub(super) fn message_facts(
        &self,
        raised: &RaisedMessage,
        reached: &BTreeSet<MemberId>,
        member: MemberId,
        shown: &Shown,
    ) -> MessageFacts {
        MessageFacts {
            importance: raised.message.importance,
            posted_at: raised.message.created_at,
            reaches_member: reached.contains(&member),
            written_by_dibs: raised.message.author.is_system(),
            shown: shown.to(member, raised.message.id),
            asks_grant: raised.asks_grant,
            escalation_to_member: raised
                .escalation_arbiters
                .as_ref()
                .is_some_and(|arbiters| arbiters.contains(&member)),
            confirmed_since: self.confirmed_since(member),
        }
    }

    /// The facts of an escalation, from `member`'s point of view: whether they are one of
    /// `arbiters`, whether it is settled, and when it was raised.
    pub(super) fn escalation_facts(
        &self,
        message: MessageId,
        arbiters: &BTreeSet<MemberId>,
        raised_at: OffsetDateTime,
        member: MemberId,
    ) -> EscalationFacts {
        EscalationFacts {
            member_is_arbiter: arbiters.contains(&member),
            settled: !self.escalation_open(message),
            raised_at,
            confirmed_since: self.confirmed_since(member),
        }
    }

    /// The line of a notice that tells of `subject`, whose message is `raised`; `None` for a
    /// message at a normal importance, which no notice tells of.
    pub(super) fn notice_line(
        &self,
        subject: NotifySubject,
        raised: &RaisedMessage,
    ) -> Option<NoticeLine> {
        let message = &raised.message;
        let (kind, from) = match subject {
            NotifySubject::Escalation(_) => (NoticeKind::Escalation, None),
            NotifySubject::Message(_) => (
                NoticeKind::for_message(message.importance)?,
                message
                    .author
                    .member()
                    .and_then(|author| self.handles.get(&author).cloned()),
            ),
        };
        Some(NoticeLine {
            kind,
            from,
            subject: raised.thread.subject.clone(),
            path: inbox_path(raised.thread.id, message.id),
        })
    }
}

/// Which members were shown which messages.
#[derive(Debug, Default)]
pub(super) struct Shown(BTreeSet<(MemberId, MessageId)>);

impl Shown {
    /// Reads, for each of `members` and each of `messages`, whether the member was shown it: one
    /// read of the deliveries per member, and one of the reads and one of the acknowledgements per
    /// message.
    pub(super) async fn load(
        work: &mut Work,
        members: &BTreeSet<MemberId>,
        messages: &BTreeSet<MessageId>,
    ) -> Result<Self, AppError> {
        let project = work.project_id();
        let mut shown = BTreeSet::new();
        if members.is_empty() || messages.is_empty() {
            return Ok(Self(shown));
        }
        for message in messages {
            for read in work.reads_of(project, *message).await? {
                shown.insert((read.member, *message));
            }
            for ack in work.acks(project, *message).await? {
                shown.insert((ack.member, *message));
            }
        }
        let subjects: Vec<DeliverySubject> = messages
            .iter()
            .copied()
            .map(DeliverySubject::Message)
            .collect();
        for member in members {
            for delivery in work.deliveries(project, *member, &subjects).await? {
                if let DeliverySubject::Message(message) = delivery.subject {
                    shown.insert((*member, message));
                }
            }
        }
        Ok(Self(shown))
    }

    /// Whether the member was shown the message.
    pub(super) fn to(&self, member: MemberId, message: MessageId) -> bool {
        self.0.contains(&(member, message))
    }
}

/// The message a subject names: the raised message itself, or the message of the escalation.
pub(super) const fn subject_message(subject: NotifySubject) -> MessageId {
    match subject {
        NotifySubject::Message(message) | NotifySubject::Escalation(message) => message,
    }
}

/// The raised message of this id, with what decides whom it tells; `None` when it is gone or
/// was never raised.
pub(super) async fn raised_of(
    work: &mut Work,
    message: MessageId,
) -> Result<Option<RaisedMessage>, AppError> {
    let project = work.project_id();
    let Some(record) = work.message(project, message).await? else {
        return Ok(None);
    };
    let at = record.created_at;
    Ok(work
        .raised_messages(project, at, at + Duration::nanoseconds(1))
        .await?
        .into_iter()
        .find(|raised| raised.message.id == message))
}

/// The pending notifications, of whatever members, that are no longer to be sent at `now`, by
/// the withdraw rules of their subjects, with the raised message of every subject still standing.
/// A notification whose subject is gone is withdrawn: there is nothing left to tell of.
pub(super) async fn withdrawals(
    work: &mut Work,
    scene: &Scene,
    pending: &[NotificationRecord],
    now: OffsetDateTime,
) -> Result<(BTreeSet<NotificationId>, BTreeMap<MessageId, RaisedMessage>), AppError> {
    let mut raised = BTreeMap::new();
    for notification in pending {
        let message = subject_message(notification.subject);
        if let Entry::Vacant(slot) = raised.entry(message)
            && let Some(found) = raised_of(work, message).await?
        {
            slot.insert(found);
        }
    }
    let members: BTreeSet<MemberId> = pending.iter().map(|n| n.member).collect();
    let messages: BTreeSet<MessageId> = pending
        .iter()
        .filter_map(|n| match n.subject {
            NotifySubject::Message(message) => Some(message),
            NotifySubject::Escalation(_) => None,
        })
        .collect();
    let shown = Shown::load(work, &members, &messages).await?;
    let mut withdrawn = BTreeSet::new();
    for notification in pending {
        let Some(found) = raised.get(&subject_message(notification.subject)) else {
            withdrawn.insert(notification.id);
            continue;
        };
        if subject_withdrawn(scene, notification, found, &shown, now) {
            withdrawn.insert(notification.id);
        }
    }
    Ok((withdrawn, raised))
}

/// Whether a pending notification is withdrawn at `now`, by the withdraw rule of its subject.
fn subject_withdrawn(
    scene: &Scene,
    notification: &NotificationRecord,
    raised: &RaisedMessage,
    shown: &Shown,
    now: OffsetDateTime,
) -> bool {
    let member = notification.member;
    let present = scene.is_present(member);
    match notification.subject {
        NotifySubject::Message(_) => {
            let facts = scene.message_facts(raised, &scene.reached_by(raised), member, shown);
            message_notification_withdrawn(&facts, present, notification.created_at, now)
        }
        NotifySubject::Escalation(message) => {
            let arbiters = raised.escalation_arbiters.clone().unwrap_or_default();
            let facts =
                scene.escalation_facts(message, &arbiters, raised.message.created_at, member);
            escalation_notification_withdrawn(&facts, present, notification.created_at, now)
        }
    }
}
