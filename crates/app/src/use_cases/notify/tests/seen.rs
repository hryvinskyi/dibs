//! Which raised messages a member is told about, from what the store holds of them.

use time::Duration;

use dibs_domain::ids::{ItemId, MessageId};
use dibs_domain::message::Importance;
use dibs_domain::notify::{ChannelKind, NotifySubject, inbox_path};

use super::*;
use crate::records::SendState;
use crate::use_cases::testing::Person;
use crate::use_cases::{
    AckMessage, AskGrant, AskGrantInput, ClaimDelivery, ClaimItem, ClaimItemInput, DeliveryAsk,
    MarkRead,
};

#[tokio::test]
async fn an_unseen_raised_message_is_told_once_on_every_confirmed_channel_of_its_recipient() {
    let world = World::new().await;
    let alice = world.env.alice.actor.member;
    world
        .confirmed(alice, ChannelKind::Slack, "U0ALICE01")
        .await;
    world.confirmed(alice, ChannelKind::Telegram, "4242").await;
    let (thread, message) = world
        .message(
            &world.env.bob,
            "alice",
            "Billing deploy",
            Importance::Urgent,
        )
        .await;
    world.advance(Duration::minutes(9));
    assert_eq!(world.tick().await.created, 0, "nine minutes is too soon");
    world.advance(Duration::minutes(1));
    assert_eq!(world.tick().await.created, 1);
    let made = world.pending(alice, NotifySubject::Message(message)).await;
    let kinds: Vec<ChannelKind> = world
        .sends_of(made.id)
        .await
        .iter()
        .map(|send| send.kind)
        .collect();
    assert_eq!(kinds, [ChannelKind::Slack, ChannelKind::Telegram]);
    assert_eq!(
        world.tick().await.created,
        0,
        "a second sweep makes no second one"
    );

    world.send().await;
    for sender in [&world.slack, &world.telegram] {
        let told = notices(sender);
        let [notice] = told.as_slice() else {
            panic!("one notice on each channel: {told:?}");
        };
        let [line] = notice.lines.as_slice() else {
            panic!("one line: {notice:?}");
        };
        assert_eq!(line.path, inbox_path(thread, message));
        assert_eq!(line.subject, "Billing deploy");
        assert!(line.headline.contains("bob"), "{}", line.headline);
        assert!(notice.title.contains("widgets"), "{}", notice.title);
    }
    assert_eq!(
        world.slack.taken()[0].to.as_str(),
        "U0ALICE01",
        "each channel's own address"
    );
    assert!(
        world
            .sends_of(made.id)
            .await
            .iter()
            .all(|send| matches!(send.state, SendState::Sent { .. }))
    );
    assert!(matches!(
        world.notification(made.id).await.unwrap().state,
        NotificationState::Done { .. }
    ));
    world.advance(Duration::hours(1));
    world.pass().await;
    assert_eq!(world.slack.calls().len(), 1, "told once");
}

/// How a member can be shown a message before the ten minutes are up.
#[derive(Debug, Clone, Copy)]
enum Shown {
    DeliveredToASession,
    Read,
    Acknowledged,
}

async fn show(world: &World, who: &Person, how: Shown, thread: ThreadId, message: MessageId) {
    match how {
        Shown::DeliveredToASession => {
            ClaimDelivery::new(&world.deps)
                .execute(&who.actor, who.session, DeliveryAsk::Message(message))
                .await
                .unwrap();
        }
        Shown::Read => {
            MarkRead::new(&world.deps)
                .execute(&who.actor, thread)
                .await
                .unwrap();
        }
        Shown::Acknowledged => {
            AckMessage::new(&world.deps)
                .execute(&who.actor, message)
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
async fn a_message_shown_to_its_recipient_within_ten_minutes_is_never_told() {
    for how in [Shown::DeliveredToASession, Shown::Read, Shown::Acknowledged] {
        let world = World::new().await;
        let alice = &world.env.alice;
        world
            .confirmed(alice.actor.member, ChannelKind::Slack, "U0ALICE01")
            .await;
        let (shown_thread, shown) = world
            .message(&world.env.bob, "alice", "Seen in time", Importance::Urgent)
            .await;
        let (unseen_thread, unseen) = world
            .message(&world.env.bob, "alice", "Never seen", Importance::Urgent)
            .await;
        world.advance(Duration::minutes(5));
        show(&world, alice, how, shown_thread, shown).await;
        world.advance(Duration::minutes(5));
        world.pass().await;
        assert_eq!(
            paths(&world.slack),
            [inbox_path(unseen_thread, unseen)],
            "{how:?}: only the message she was not shown is told"
        );
    }
}

#[tokio::test]
async fn a_message_read_after_the_sweep_and_before_the_send_is_withdrawn_and_leaves_the_queue() {
    let world = World::new().await;
    let alice = &world.env.alice;
    world
        .confirmed(alice.actor.member, ChannelKind::Slack, "U0ALICE01")
        .await;
    let (thread, message) = world
        .message(&world.env.bob, "alice", "Read late", Importance::High)
        .await;
    world.advance(Duration::minutes(10));
    world.tick().await;
    let made = world
        .pending(alice.actor.member, NotifySubject::Message(message))
        .await;
    MarkRead::new(&world.deps)
        .execute(&alice.actor, thread)
        .await
        .unwrap();
    world.send().await;
    assert!(world.slack.calls().is_empty(), "nothing is sent");
    assert!(is_withdrawn(&world.notification(made.id).await.unwrap()));
    assert!(world.queue_is_empty().await);
}

async fn claim(world: &World, who: &Person, item: ItemId, areas: &[&str]) {
    ClaimItem::new(&world.deps)
        .execute(
            &who.actor,
            ClaimItemInput {
                branches: Default::default(),
                wide: None,
                item,
                session: who.session,
                areas: areas.iter().map(|area| (*area).to_owned()).collect(),
                kind: None,
            },
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn a_request_for_a_grant_is_never_told_though_it_is_high() {
    let world = World::new().await;
    let alice = &world.env.alice;
    let bob = &world.env.bob;
    world
        .confirmed(alice.actor.member, ChannelKind::Slack, "U0ALICE01")
        .await;
    let alices = world.env.item("gh:acme/widgets#1").await;
    let bobs = world.env.item("gh:acme/widgets#2").await;
    claim(&world, alice, alices, &["billing"]).await;
    claim(&world, bob, bobs, &[]).await;
    AskGrant::new(&world.deps)
        .execute(
            &bob.actor,
            AskGrantInput {
                item: bobs,
                area: "billing".to_owned(),
            },
        )
        .await
        .unwrap();
    let (thread, message) = world
        .message(bob, "alice", "Lunch?", Importance::High)
        .await;
    world.advance(Duration::minutes(10));
    world.pass().await;
    assert_eq!(
        paths(&world.slack),
        [inbox_path(thread, message)],
        "only the high message bob wrote himself is told"
    );
}
