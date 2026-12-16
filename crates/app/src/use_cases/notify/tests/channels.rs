//! Setting, confirming and removing a member's channel.

use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use time::Duration;

use yw_domain::ids::ProjectId;
use yw_domain::message::Importance;
use yw_domain::notify::{CONFIRM_FOR, ChannelKind, NotifySubject};

use super::*;
use crate::AppError;
use crate::fakes::RecordingSender;
use crate::ports::Store;
use crate::use_cases::{CODE_RESEND_AFTER, ChannelSet, ChannelStanding, ManageChannels};

/// A channel that, when asked to send, reads what the store has committed of the member's
/// channels of its kind.
struct Probe {
    store: Arc<dyn Store>,
    project: ProjectId,
    member: MemberId,
    seen: Mutex<Vec<Option<ChannelState>>>,
}

#[async_trait]
impl ChannelSender for Probe {
    fn kind(&self) -> ChannelKind {
        ChannelKind::Slack
    }

    async fn send(&self, _to: &ChannelAddress, _what: &Outgoing) -> Result<(), SendFailure> {
        let mut tx = self.store.read().await.unwrap();
        let state = tx
            .channels_of(self.project, self.member)
            .await
            .unwrap()
            .into_iter()
            .find(|channel| channel.kind == ChannelKind::Slack)
            .map(|channel| channel.state);
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(state);
        Ok(())
    }
}

#[tokio::test]
async fn the_code_goes_out_after_the_pending_channel_is_committed_and_confirms_it() {
    let world = World::new().await;
    let alice = &world.env.alice.actor;
    let probe = Arc::new(Probe {
        store: world.deps.store.clone(),
        project: world.env.project,
        member: alice.member,
        seen: Mutex::new(Vec::new()),
    });
    let senders: [Arc<dyn ChannelSender>; 1] = [probe.clone()];
    let deps = Dependencies {
        channels: Arc::new(ChannelRegistry::new(senders)),
        ..world.deps.clone()
    };
    let set = ManageChannels::new(&deps)
        .set(alice, ChannelKind::Slack, Some("U0ALICE01"))
        .await
        .unwrap();
    assert!(matches!(set, ChannelSet::CodeSent { .. }), "{set:?}");
    let seen = probe.seen.lock().unwrap().clone();
    assert!(
        matches!(
            seen.as_slice(),
            [Some(ChannelState::Pending {
                address: Some(_),
                ..
            })]
        ),
        "the pending channel was committed when the code went out: {seen:?}"
    );

    let channels = world.channels();
    world.advance(CODE_RESEND_AFTER);
    channels
        .set(alice, ChannelKind::Slack, Some("U0ALICE01"))
        .await
        .unwrap();
    let code = code_in(&world.slack.taken()[0].what);
    let confirmed = channels.confirm(alice, &code.to_lowercase()).await.unwrap();
    assert_eq!(confirmed.kind, ChannelKind::Slack);
    assert_eq!(confirmed.address.as_str(), "U0ALICE01");
    let listed = channels.list(alice).await.unwrap();
    let slack = listed
        .iter()
        .find(|view| view.kind == ChannelKind::Slack)
        .unwrap();
    assert!(
        matches!(&slack.standing, Some(ChannelStanding::Confirmed { address, .. }) if address.as_str() == "U0ALICE01"),
        "{slack:?}"
    );
}

impl World {
    pub(super) fn channels(&self) -> ManageChannels {
        ManageChannels::new(&self.deps)
    }
}

#[tokio::test]
async fn a_wrong_code_counts_a_try_on_every_pending_channel_and_answers_the_fewest_left() {
    let world = World::new().await;
    let alice = &world.env.alice.actor;
    let channels = world.channels();
    assert_eq!(
        channels
            .confirm(alice, "ZZZZZZZZZZ")
            .await
            .unwrap_err()
            .code(),
        "nothing_to_confirm"
    );
    channels
        .set(alice, ChannelKind::Slack, Some("U0ALICE01"))
        .await
        .unwrap();
    let wrong = || channels.confirm(alice, "ZZZZZZZZZZ");
    for left in [4, 3] {
        assert!(
            matches!(wrong().await, Err(AppError::ConfirmWrong { left: l }) if l == left),
            "{left}"
        );
    }
    let deps_with_email = {
        let email = Arc::new(RecordingSender::new(ChannelKind::Email));
        let senders: [Arc<dyn ChannelSender>; 2] = [world.slack.clone(), email];
        Dependencies {
            channels: Arc::new(ChannelRegistry::new(senders)),
            ..world.deps.clone()
        }
    };
    let with_email = ManageChannels::new(&deps_with_email);
    with_email
        .set(alice, ChannelKind::Email, Some("alice@example.com"))
        .await
        .unwrap();
    for left in [2, 1] {
        let answer = with_email.confirm(alice, "ZZZZZZZZZZ").await;
        assert!(
            matches!(answer, Err(AppError::ConfirmWrong { left: l }) if l == left),
            "the fewest left among Slack and email: {answer:?}"
        );
    }
    let ended = with_email.confirm(alice, "ZZZZZZZZZZ").await.unwrap_err();
    assert_eq!(
        ended.code(),
        "confirm_exhausted",
        "Slack's fifth wrong code"
    );
    assert!(
        world
            .channel(alice.member, ChannelKind::Slack)
            .await
            .is_none()
    );
    assert!(
        matches!(
            with_email.confirm(alice, "ZZZZZZZZZZ").await,
            Err(AppError::ConfirmWrong { left: 1 })
        ),
        "email keeps its own tries"
    );
}

#[tokio::test]
async fn a_code_is_refused_as_expired_from_fifteen_minutes_on_right_or_wrong() {
    let world = World::new().await;
    let alice = &world.env.alice.actor;
    let channels = world.channels();
    channels
        .set(alice, ChannelKind::Slack, Some("U0ALICE01"))
        .await
        .unwrap();
    let code = code_in(&world.slack.taken()[0].what);
    world.advance(CONFIRM_FOR);
    for text in [code.as_str(), "ZZZZZZZZZZ"] {
        assert_eq!(
            channels.confirm(alice, text).await.unwrap_err().code(),
            "confirm_expired"
        );
    }
}

/// What becomes of a member's first code before they ask for another.
#[derive(Debug, Clone, Copy)]
enum AfterTheCode {
    Kept,
    Removed,
    Exhausted,
    Confirmed,
}

#[tokio::test]
async fn a_new_code_for_a_kind_waits_a_minute_after_the_last_whatever_became_of_the_channel() {
    for after in [
        AfterTheCode::Kept,
        AfterTheCode::Removed,
        AfterTheCode::Exhausted,
        AfterTheCode::Confirmed,
    ] {
        let world = World::new().await;
        let alice = &world.env.alice.actor;
        let channels = world.channels();
        let start = world.now();
        channels
            .set(alice, ChannelKind::Slack, Some("U0ALICE01"))
            .await
            .unwrap();
        match after {
            AfterTheCode::Kept => {}
            AfterTheCode::Removed => {
                assert!(channels.remove(alice, ChannelKind::Slack).await.unwrap());
            }
            AfterTheCode::Exhausted => {
                for _ in 0..4 {
                    channels.confirm(alice, "ZZZZZZZZZZ").await.unwrap_err();
                }
                let ended = channels.confirm(alice, "ZZZZZZZZZZ").await.unwrap_err();
                assert_eq!(ended.code(), "confirm_exhausted");
            }
            AfterTheCode::Confirmed => {
                let code = code_in(&world.slack.taken()[0].what);
                channels.confirm(alice, &code).await.unwrap();
            }
        }
        world.advance(CODE_RESEND_AFTER - Duration::seconds(1));
        let refused = channels
            .set(alice, ChannelKind::Slack, Some("U0OTHER01"))
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "code_too_soon", "{after:?}");
        assert!(
            matches!(refused, AppError::CodeTooSoon { retry_at } if retry_at == start + CODE_RESEND_AFTER),
            "{after:?}: {refused:?}"
        );
        assert_eq!(world.slack.taken().len(), 1, "{after:?}: one code a minute");
        channels
            .set(alice, ChannelKind::Telegram, None)
            .await
            .unwrap();
        world.advance(Duration::seconds(1));
        channels
            .set(alice, ChannelKind::Slack, Some("U0OTHER01"))
            .await
            .unwrap();
        assert_eq!(
            world.slack.taken().len(),
            2,
            "{after:?}: a minute on, a new code"
        );
    }
}

#[tokio::test]
async fn an_address_the_channel_will_not_take_is_unreachable_and_may_be_set_again_at_once() {
    let world = World::new().await;
    let alice = &world.env.alice.actor;
    let channels = world.channels();
    world.slack.answer([Err(failure(
        SendFailureKind::AddressGone,
        FailureReason::UnknownAddress,
    ))]);
    let refused = channels
        .set(alice, ChannelKind::Slack, Some("U0NOBODY1"))
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "channel_unreachable");
    assert!(!refused.to_string().contains("U0NOBODY1"));
    assert!(
        world
            .channel(alice.member, ChannelKind::Slack)
            .await
            .is_none()
    );
    channels
        .set(alice, ChannelKind::Slack, Some("U0ALICE01"))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_kind_the_server_cannot_send_on_or_an_address_it_cannot_be_is_refused() {
    let world = World::new().await;
    let alice = &world.env.alice.actor;
    let senders: [Arc<dyn ChannelSender>; 2] = [world.slack.clone(), world.telegram.clone()];
    let no_inbox = Dependencies {
        channels: Arc::new(ChannelRegistry::new(senders)),
        link_inbox: None,
        ..world.deps.clone()
    };
    let cases = [
        (
            world
                .channels()
                .set(alice, ChannelKind::Email, Some("alice@example.com"))
                .await,
            "channel_unavailable",
        ),
        (
            ManageChannels::new(&no_inbox)
                .set(alice, ChannelKind::Telegram, None)
                .await,
            "channel_unavailable",
        ),
        (
            world
                .channels()
                .set(alice, ChannelKind::Slack, Some("alice"))
                .await,
            "channel_address_invalid",
        ),
    ];
    for (answer, code) in cases {
        assert_eq!(answer.unwrap_err().code(), code);
    }
    let offered: Vec<ChannelKind> = ManageChannels::new(&no_inbox)
        .list(alice)
        .await
        .unwrap()
        .iter()
        .filter(|view| view.offered)
        .map(|view| view.kind)
        .collect();
    assert_eq!(
        offered,
        [ChannelKind::Slack],
        "Telegram needs the bot's inbox"
    );
    assert!(world.slack.calls().is_empty(), "nothing was sent");
}

/// What a member does to a confirmed channel that has a notice waiting.
#[derive(Debug, Clone, Copy)]
enum Change {
    SetToAnotherAddress,
    Remove,
}

#[tokio::test]
async fn changing_a_confirmed_channel_drops_what_waited_for_it_and_only_the_code_goes_out() {
    for change in [Change::SetToAnotherAddress, Change::Remove] {
        let world = World::new().await;
        let alice = &world.env.alice.actor;
        world
            .confirmed(alice.member, ChannelKind::Slack, "U0ALICE01")
            .await;
        let (_, message) = world
            .message(&world.env.bob, "alice", "Waiting", Importance::Urgent)
            .await;
        world.advance(Duration::minutes(10));
        world.tick().await;
        let made = world
            .pending(alice.member, NotifySubject::Message(message))
            .await;
        assert_eq!(world.sends_of(made.id).await.len(), 1);
        match change {
            Change::SetToAnotherAddress => {
                world
                    .channels()
                    .set(alice, ChannelKind::Slack, Some("U0ALICE02"))
                    .await
                    .unwrap();
            }
            Change::Remove => {
                assert!(
                    world
                        .channels()
                        .remove(alice, ChannelKind::Slack)
                        .await
                        .unwrap()
                );
            }
        }
        assert!(world.sends_of(made.id).await.is_empty(), "{change:?}");
        world.pass().await;
        let calls = world.slack.calls();
        assert!(
            calls
                .iter()
                .all(|call| matches!(call.what, Outgoing::Plain(_))),
            "{change:?}: only a code goes out: {calls:?}"
        );
    }
}

#[tokio::test]
async fn a_member_removes_their_address_from_where_the_project_moved_and_sets_none_there_again() {
    let world = World::new().await;
    let alice = &world.env.alice.actor;
    let channels = world.channels();
    world
        .confirmed(alice.member, ChannelKind::Slack, "U0ALICE01")
        .await;
    world.env.move_away(None).await;

    assert!(channels.remove(alice, ChannelKind::Slack).await.unwrap());

    let mut tx = world.deps.store.read().await.unwrap();
    let left = tx.channels_of(alice.project, alice.member).await.unwrap();
    assert!(left.is_empty(), "{left:?}");
    let refused = channels
        .set(alice, ChannelKind::Slack, Some("U0ALICE01"))
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "project_moved");
}
