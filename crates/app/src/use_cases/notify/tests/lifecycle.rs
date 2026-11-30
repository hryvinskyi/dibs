//! What goes with a member's removal, and what the retention prunes.

use time::Duration;

use dibs_domain::handle::Handle;
use dibs_domain::message::Importance;
use dibs_domain::notify::{CONFIRM_FOR, ChannelKind, NOTIFY_LOOKBACK, NotifySubject};

use super::*;
use crate::use_cases::{Prune, RemoveMember};

#[tokio::test]
async fn a_removed_member_loses_their_channels_and_is_sent_nothing_that_waited() {
    let world = World::new().await;
    let bob = world.env.bob.actor.member;
    world.confirmed(bob, ChannelKind::Slack, "U0BOB0001").await;
    let (_, message) = world
        .message(&world.env.alice, "bob", "Before you go", Importance::Urgent)
        .await;
    world.advance(Duration::minutes(10));
    world.tick().await;
    let made = world.pending(bob, NotifySubject::Message(message)).await;
    RemoveMember::new(&world.deps)
        .execute(&world.env.alice.actor, &Handle::parse("bob").unwrap())
        .await
        .unwrap();
    assert!(world.channel(bob, ChannelKind::Slack).await.is_none());
    assert!(is_withdrawn(&world.notification(made.id).await.unwrap()));
    world.pass().await;
    assert!(world.slack.calls().is_empty());
    assert!(world.queue_is_empty().await);
}

#[tokio::test]
async fn the_retention_prunes_notifications_settled_thirty_days_ago_and_codes_that_expired() {
    let world = World::new().await;
    let alice = world.env.alice.actor.member;
    world
        .confirmed(alice, ChannelKind::Slack, "U0ALICE01")
        .await;
    let (_, message) = world
        .message(&world.env.bob, "alice", "Long ago", Importance::Urgent)
        .await;
    world.advance(Duration::minutes(10));
    world.tick().await;
    let made = world.pending(alice, NotifySubject::Message(message)).await;
    world.send().await;
    world
        .channels()
        .set(&world.env.bob.actor, ChannelKind::Slack, Some("U0BOB0001"))
        .await
        .unwrap();
    let bob = world.env.bob.actor.member;

    world.advance(CONFIRM_FOR);
    Prune::new(&world.deps).execute().await.unwrap();
    assert!(
        world.channel(bob, ChannelKind::Slack).await.is_none(),
        "the code expired"
    );
    world.advance(Duration::days(30) - CONFIRM_FOR);
    Prune::new(&world.deps).execute().await.unwrap();
    assert!(
        world.notification(made.id).await.is_some(),
        "kept for thirty days"
    );
    world.advance(Duration::nanoseconds(1));
    Prune::new(&world.deps).execute().await.unwrap();
    assert!(world.notification(made.id).await.is_none());
}

#[tokio::test]
async fn the_retention_withdraws_a_notification_left_pending_for_a_day_after_its_channel_went() {
    let world = World::new().await;
    let alice = world.env.alice.actor.member;
    world
        .confirmed(alice, ChannelKind::Slack, "U0ALICE01")
        .await;
    let (_, message) = world
        .message(
            &world.env.bob,
            "alice",
            "Nobody to tell",
            Importance::Urgent,
        )
        .await;
    world.advance(Duration::minutes(10));
    world.tick().await;
    let made = world.pending(alice, NotifySubject::Message(message)).await;
    world
        .channels()
        .remove(&world.env.alice.actor, ChannelKind::Slack)
        .await
        .unwrap();

    world.advance(NOTIFY_LOOKBACK - Duration::nanoseconds(1));
    Prune::new(&world.deps).execute().await.unwrap();
    assert_eq!(
        world.notification(made.id).await.unwrap().state,
        NotificationState::Pending,
        "not yet a day"
    );
    world.advance(Duration::nanoseconds(1));
    Prune::new(&world.deps).execute().await.unwrap();
    assert!(is_withdrawn(&world.notification(made.id).await.unwrap()));
}
