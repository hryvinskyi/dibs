//! What a member is told about, and when: the raised messages and the escalations that wait for
//! them, when each falls due, and when a notification not yet sent is withdrawn.

use std::fmt;

use thiserror::Error;
use time::{Duration, OffsetDateTime};

use crate::ids::MessageId;
use crate::message::Importance;

/// How long a raised message waits, unseen, before the member it reaches is told about it.
pub const NOTIFY_AFTER: Duration = Duration::minutes(10);

/// How old a message or an escalation may be and still be told about, and how long a notification
/// may wait to be sent before it is withdrawn.
pub const NOTIFY_LOOKBACK: Duration = Duration::hours(24);

/// What a member is told about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NotifySubject {
    /// A raised message that reached them.
    Message(MessageId),
    /// An escalation that waits for them as arbiter, named by the escalation's own message.
    Escalation(MessageId),
}

/// Why a text is not a notification's subject.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NotifySubjectError {
    /// The text is neither `message:<id>` nor `escalation:<id>`.
    #[error("a notification is of message:<id> or escalation:<id>")]
    Malformed,
}

impl NotifySubject {
    /// The prefix of a message's key.
    const MESSAGE: &'static str = "message:";
    /// The prefix of an escalation's key.
    const ESCALATION: &'static str = "escalation:";

    /// The subject as one stable text: `message:<id>` or `escalation:<id>`.
    pub fn key(&self) -> String {
        match self {
            Self::Message(message) => format!("{}{message}", Self::MESSAGE),
            Self::Escalation(message) => format!("{}{message}", Self::ESCALATION),
        }
    }

    /// The subject a key names.
    ///
    /// # Errors
    /// [`NotifySubjectError::Malformed`] for any other text.
    pub fn parse(key: &str) -> Result<Self, NotifySubjectError> {
        if let Some(id) = key.strip_prefix(Self::MESSAGE) {
            return message_id(id).map(Self::Message);
        }
        if let Some(id) = key.strip_prefix(Self::ESCALATION) {
            return message_id(id).map(Self::Escalation);
        }
        Err(NotifySubjectError::Malformed)
    }
}

/// The message id written in decimal digits only.
fn message_id(text: &str) -> Result<MessageId, NotifySubjectError> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) {
        return Err(NotifySubjectError::Malformed);
    }
    text.parse::<u64>()
        .map(MessageId)
        .map_err(|_| NotifySubjectError::Malformed)
}

impl fmt::Display for NotifySubject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.key())
    }
}

/// What dibs stores about one message, from the point of view of one member, that decides whether
/// they are told about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageFacts {
    /// How much the message asks for attention.
    pub importance: Importance,
    /// When it was posted.
    pub posted_at: OffsetDateTime,
    /// Whether it reaches the member. A message never reaches the member it speaks for, so what
    /// they wrote, or dibs wrote on their behalf, never reaches them.
    pub reaches_member: bool,
    /// Whether dibs wrote it rather than a member.
    pub written_by_dibs: bool,
    /// Whether it was shown to the member: delivered to one of their sessions, read by them, or
    /// acknowledged by them. This is not the inbox's list of what to deliver, which keeps pressing
    /// a read message until it is acknowledged; a member who read a message has seen it.
    pub shown: bool,
    /// Whether it carries a request for a grant.
    pub asks_grant: bool,
    /// Whether it is the message of an escalation, open or settled, that has the member as an
    /// arbiter: the escalation tells them itself.
    pub escalation_to_member: bool,
    /// When the earliest of the member's confirmed channels was confirmed; `None` while they have
    /// none.
    pub confirmed_since: Option<OffsetDateTime>,
}

/// The least importance of a message that is told about: high for a member's, urgent for what
/// dibs wrote, since dibs writes many high notices that the inbox answers well enough.
const fn least_told(written_by_dibs: bool) -> Importance {
    if written_by_dibs {
        Importance::Urgent
    } else {
        Importance::High
    }
}

/// Whether a member is told about a message at `now`. They are when it is raised — high or urgent
/// from a member, urgent from dibs — reaches them, was not shown to them, carries no request for a
/// grant, is not the message of an escalation that has them as arbiter, was posted at or after
/// they first confirmed a channel, and is at least [`NOTIFY_AFTER`] and at most
/// [`NOTIFY_LOOKBACK`] old.
pub fn message_notification_due(facts: &MessageFacts, now: OffsetDateTime) -> bool {
    let age = now - facts.posted_at;
    facts.importance >= least_told(facts.written_by_dibs)
        && facts.reaches_member
        && !facts.shown
        && !facts.asks_grant
        && !facts.escalation_to_member
        && facts
            .confirmed_since
            .is_some_and(|since| since <= facts.posted_at)
        && NOTIFY_AFTER <= age
        && age <= NOTIFY_LOOKBACK
}

/// Whether a member is told now that a notification of a message, made at `created_at` and not yet
/// sent, is no longer to be sent: the message was shown to them, no longer reaches them, or they
/// are no longer a member; or it has waited [`NOTIFY_LOOKBACK`], so that a member who confirms a
/// channel days later is not told about what is long past.
pub fn message_notification_withdrawn(
    facts: &MessageFacts,
    member_present: bool,
    created_at: OffsetDateTime,
    now: OffsetDateTime,
) -> bool {
    facts.shown || !facts.reaches_member || !member_present || waited_too_long(created_at, now)
}

/// What dibs stores about one escalation, from the point of view of one member, that decides
/// whether they are told about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EscalationFacts {
    /// Whether the member is one of its arbiters.
    pub member_is_arbiter: bool,
    /// Whether one of its arbiters settled it.
    pub settled: bool,
    /// When it was raised.
    pub raised_at: OffsetDateTime,
    /// When the earliest of the member's confirmed channels was confirmed; `None` while they have
    /// none.
    pub confirmed_since: Option<OffsetDateTime>,
}

/// Whether a member is told about an escalation at `now`: at once, when they are one of its
/// arbiters, it is open, it was raised at or after they first confirmed a channel, and it is at
/// most [`NOTIFY_LOOKBACK`] old.
pub fn escalation_notification_due(facts: &EscalationFacts, now: OffsetDateTime) -> bool {
    facts.member_is_arbiter
        && !facts.settled
        && facts
            .confirmed_since
            .is_some_and(|since| since <= facts.raised_at)
        && now - facts.raised_at <= NOTIFY_LOOKBACK
}

/// Whether a notification of an escalation, made at `created_at` and not yet sent, is no longer to
/// be sent: the escalation was settled, the member is not one of its arbiters, or they are no
/// longer a member; or it has waited [`NOTIFY_LOOKBACK`].
pub fn escalation_notification_withdrawn(
    facts: &EscalationFacts,
    member_present: bool,
    created_at: OffsetDateTime,
    now: OffsetDateTime,
) -> bool {
    facts.settled || !facts.member_is_arbiter || !member_present || waited_too_long(created_at, now)
}

/// Whether a notification made at `created_at` has waited [`NOTIFY_LOOKBACK`] by `now`, and so is
/// withdrawn if it is still waiting to be sent.
pub fn waited_too_long(created_at: OffsetDateTime, now: OffsetDateTime) -> bool {
    now - created_at >= NOTIFY_LOOKBACK
}
