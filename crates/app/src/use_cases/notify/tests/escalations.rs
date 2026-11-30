//! An escalation tells its arbiters at once, and its own message never tells them again.

use time::Duration;

use dibs_domain::escalation::{EscalationReason, EscalationSubject};
use dibs_domain::notify::{ChannelKind, NotifySubject, inbox_path};

use super::*;
use crate::use_cases::testing::Person;
use crate::use_cases::{AckMessage, Escalate, EscalateInput, Escalation};

/// Settings naming alice and carol the arbiters.
const ARBITERS: &str = r#"{
    "arbiters": ["alice", "carol"],
    "areas": [{"name": "billing", "paths": ["packages/billing/**"]}]
}"#;

/// The project with arbiters alice and carol, each with a confirmed Slack channel, and bob's
/// escalation of a work item nobody holds, which reaches the two arbiters only.
async fn escalated() -> (World, Person, Escalation) {
    let world = World::with_settings(ARBITERS).await;
    let carol = world.person("carol").await;
    world
        .confirmed(
            world.env.alice.actor.member,
            ChannelKind::Slack,
            "U0ALICE01",
        )
        .await;
    world
        .confirmed(carol.actor.member, ChannelKind::Slack, "U0CAROL01")
        .await;
    let item = world.env.item("gh:acme/widgets#1").await;
    let sent = Escalate::new(&world.deps)
        .execute(
            &world.env.bob.actor,
            EscalateInput {
                subject: EscalationSubject::Item(item),
                reason: EscalationReason::parse("We both need billing today").unwrap(),
            },
        )
        .await
        .unwrap();
    (world, carol, sent)
}

#[tokio::test]
async fn an_escalation_tells_each_arbiter_at_once_and_its_urgent_message_never_tells_them_again() {
    let (world, carol, sent) = escalated().await;
    world.pass().await;
    let told = world.slack.taken();
    let mut addresses: Vec<&str> = told.iter().map(|call| call.to.as_str()).collect();
    addresses.sort_unstable();
    assert_eq!(
        addresses,
        ["U0ALICE01", "U0CAROL01"],
        "one message each, at once"
    );
    for notice in notices(&world.slack) {
        let [line] = notice.lines.as_slice() else {
            panic!("one line: {notice:?}");
        };
        assert_eq!(line.path, inbox_path(sent.thread, sent.message));
        assert!(
            line.headline.contains("escalation"),
            "told as an escalation, not as its message: {}",
            line.headline
        );
    }

    world.advance(Duration::minutes(11));
    world.pass().await;
    assert_eq!(
        world.slack.calls().len(),
        2,
        "the escalation's urgent message, unseen past ten minutes, brings no second one"
    );
    AckMessage::new(&world.deps)
        .execute(&carol.actor, sent.message)
        .await
        .unwrap();
    world.advance(Duration::minutes(1));
    world.pass().await;
    assert_eq!(world.slack.calls().len(), 2, "nor once it is settled");
    assert!(
        world
            .pending_of(world.env.alice.actor.member)
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn an_escalation_settled_after_the_sweep_and_before_the_send_is_not_sent() {
    let (world, carol, sent) = escalated().await;
    world.tick().await;
    let subject = NotifySubject::Escalation(sent.message);
    let for_alice = world.pending(world.env.alice.actor.member, subject).await;
    let for_carol = world.pending(carol.actor.member, subject).await;
    AckMessage::new(&world.deps)
        .execute(&carol.actor, sent.message)
        .await
        .unwrap();
    world.send().await;
    assert!(world.slack.calls().is_empty(), "nothing is sent for it");
    for made in [for_alice, for_carol] {
        assert!(is_withdrawn(&world.notification(made.id).await.unwrap()));
    }
    assert!(world.queue_is_empty().await);
}
