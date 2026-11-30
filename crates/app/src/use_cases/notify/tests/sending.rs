//! What becomes of a send as the channel answers it, and how many messages a channel takes.

use time::{Duration, OffsetDateTime};

use dibs_domain::message::Importance;
use dibs_domain::notify::{ChannelKind, NotifySubject, RETRY_AFTER, SendFailureKind};

use super::*;
use crate::records::SendState;
use crate::use_cases::{ChannelStanding, ManageChannels};

/// alice with a confirmed Slack channel, and a notification of bob's urgent message to her, due
/// now and not yet sent.
async fn due_for_alice() -> (World, NotificationRecord) {
    let world = World::new().await;
    let alice = world.env.alice.actor.member;
    world
        .confirmed(alice, ChannelKind::Slack, "U0ALICE01")
        .await;
    let (_, message) = world
        .message(&world.env.bob, "alice", "Deploy now", Importance::Urgent)
        .await;
    world.advance(Duration::minutes(10));
    world.tick().await;
    let made = world.pending(alice, NotifySubject::Message(message)).await;
    (world, made)
}

async fn only_send(world: &World, made: &NotificationRecord) -> SendRecord {
    let sends = world.sends_of(made.id).await;
    let [send] = sends.as_slice() else {
        panic!("one send: {sends:?}");
    };
    send.clone()
}

#[tokio::test]
async fn a_transient_failure_is_tried_again_after_the_backoff_and_arrives_once() {
    let (world, made) = due_for_alice().await;
    world.slack.answer([Err(failure(
        SendFailureKind::Transient,
        FailureReason::Timeout,
    ))]);
    world.send().await;
    let failed_at = world.now();
    let send = only_send(&world, &made).await;
    assert_eq!(send.state, SendState::Pending);
    assert_eq!(send.attempts, 1);
    assert_eq!(send.next_attempt_at, failed_at + RETRY_AFTER[0]);

    world.advance(RETRY_AFTER[0] - Duration::seconds(1));
    world.send().await;
    assert_eq!(world.slack.calls().len(), 1, "not before the backoff");
    world.advance(Duration::seconds(1));
    world.send().await;
    assert_eq!(world.slack.taken().len(), 1, "it arrives");
    assert!(matches!(
        only_send(&world, &made).await.state,
        SendState::Sent { .. }
    ));
    world.advance(Duration::hours(2));
    world.pass().await;
    assert_eq!(world.slack.calls().len(), 2, "once");
}

#[tokio::test]
async fn the_sixth_transient_failure_gives_the_send_up() {
    let (world, made) = due_for_alice().await;
    world
        .slack
        .answer((0..6).map(|_| Err(failure(SendFailureKind::Transient, FailureReason::Http5xx))));
    world.send().await;
    for delay in RETRY_AFTER {
        world.advance(delay);
        world.send().await;
    }
    assert_eq!(world.slack.calls().len(), 6);
    let send = only_send(&world, &made).await;
    assert!(
        matches!(&send.state, SendState::Failed { reason, .. } if reason == "http 5xx"),
        "{send:?}"
    );
    assert!(matches!(
        world.notification(made.id).await.unwrap().state,
        NotificationState::Done { .. }
    ));
    world.advance(Duration::hours(2));
    world.pass().await;
    assert_eq!(world.slack.calls().len(), 6, "never tried again");
}

#[tokio::test]
async fn a_permanent_failure_is_recorded_failed_and_never_tried_again() {
    let (world, made) = due_for_alice().await;
    world.slack.answer([Err(failure(
        SendFailureKind::Permanent,
        FailureReason::Http4xx,
    ))]);
    world.send().await;
    let send = only_send(&world, &made).await;
    assert!(
        matches!(&send.state, SendState::Failed { reason, .. } if reason == "http 4xx"),
        "{send:?}"
    );
    world.advance(Duration::hours(2));
    world.pass().await;
    assert_eq!(world.slack.calls().len(), 1);
    assert_eq!(
        world
            .channel(world.env.alice.actor.member, ChannelKind::Slack)
            .await
            .map(|channel| matches!(channel.state, ChannelState::Confirmed { .. })),
        Some(true),
        "a refused message breaks no channel"
    );
}

#[tokio::test]
async fn an_address_gone_breaks_the_channel_and_drops_its_waiting_sends() {
    let world = World::new().await;
    let alice = world.env.alice.actor.member;
    world
        .confirmed(alice, ChannelKind::Slack, "U0ALICE01")
        .await;
    world
        .message(&world.env.bob, "alice", "First", Importance::Urgent)
        .await;
    world.advance(Duration::seconds(30));
    world
        .message(&world.env.bob, "alice", "Second", Importance::Urgent)
        .await;
    world.slack.answer([
        Err(failure(SendFailureKind::Transient, FailureReason::Timeout)),
        Err(failure(
            SendFailureKind::AddressGone,
            FailureReason::UnknownAddress,
        )),
    ]);
    world.advance(Duration::seconds(570));
    world.pass().await;
    world.advance(Duration::seconds(30));
    world.pass().await;
    assert_eq!(
        world.slack.calls().len(),
        2,
        "the first waits for its retry; the second finds the address gone"
    );
    let channel = world.channel(alice, ChannelKind::Slack).await.unwrap();
    assert!(
        matches!(&channel.state, ChannelState::Broken { reason, .. } if reason == "unknown address"),
        "{channel:?}"
    );
    assert!(
        world.queue_is_empty().await,
        "the first's retry is gone too"
    );
    let listed = ManageChannels::new(&world.deps)
        .list(&world.env.alice.actor)
        .await
        .unwrap();
    let slack = listed
        .iter()
        .find(|view| view.kind == ChannelKind::Slack)
        .unwrap();
    assert!(
        matches!(slack.standing, Some(ChannelStanding::Broken { .. })),
        "{slack:?}"
    );

    world
        .message(&world.env.bob, "alice", "Third", Importance::Urgent)
        .await;
    world.advance(Duration::hours(1));
    world.pass().await;
    assert_eq!(world.slack.calls().len(), 2, "nothing more goes there");
}

#[tokio::test]
async fn a_refusal_of_the_servers_own_credentials_gives_up_and_leaves_the_channel_confirmed() {
    let (world, made) = due_for_alice().await;
    world.slack.answer([Err(failure(
        SendFailureKind::Permanent,
        FailureReason::Credentials,
    ))]);
    world.send().await;
    assert!(matches!(
        &only_send(&world, &made).await.state,
        SendState::Failed { reason, .. } if reason == "credentials"
    ));
    let channel = world
        .channel(world.env.alice.actor.member, ChannelKind::Slack)
        .await
        .unwrap();
    assert!(
        matches!(channel.state, ChannelState::Confirmed { .. }),
        "{channel:?}"
    );
}

#[tokio::test]
async fn six_notifications_due_within_an_hour_reach_the_channel_in_at_most_four_messages_an_hour() {
    let world = World::new().await;
    world
        .confirmed(
            world.env.alice.actor.member,
            ChannelKind::Slack,
            "U0ALICE01",
        )
        .await;
    let mut sent_at: Vec<OffsetDateTime> = Vec::new();
    let mut posted = Vec::new();
    for minute in 0..=90 {
        if minute % 10 == 0 && minute <= 50 {
            let (thread, message) = world
                .message(
                    &world.env.bob,
                    "alice",
                    &format!("Change {minute}"),
                    Importance::Urgent,
                )
                .await;
            posted.push(dibs_domain::notify::inbox_path(thread, message));
        }
        let before = world.slack.taken().len();
        world.pass().await;
        sent_at.extend((before..world.slack.taken().len()).map(|_| world.now()));
        world.advance(Duration::minutes(1));
    }
    for at in &sent_at {
        let in_hour = sent_at
            .iter()
            .filter(|other| *at - Duration::hours(1) < **other && **other <= *at)
            .count();
        assert!(
            in_hour <= 4,
            "{in_hour} messages in the hour to {at}: {sent_at:?}"
        );
    }
    let mut told = paths(&world.slack);
    told.sort();
    posted.sort();
    assert_eq!(told, posted, "each notification in exactly one message");
    let lines: Vec<usize> = notices(&world.slack)
        .iter()
        .map(|notice| notice.lines.len())
        .collect();
    assert_eq!(
        lines,
        [1, 1, 1, 1, 2],
        "the two that waited for the hour go out together"
    );
}
