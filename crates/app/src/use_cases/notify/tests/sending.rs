//! What becomes of a send as the channel answers it, and how many messages a channel takes.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;

use time::{Duration, OffsetDateTime};
use tracing::field::{Field, Visit};
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

use yw_domain::message::Importance;
use yw_domain::notify::{ChannelKind, NotifySubject, RETRY_AFTER, SendFailureKind};

use super::*;
use crate::records::SendState;
use crate::use_cases::{ChannelStanding, ManageChannels};

/// One event the code logged: its level and each of its fields, as it would print.
#[derive(Debug, Clone)]
struct Logged {
    level: Level,
    fields: BTreeMap<String, String>,
}

impl Logged {
    fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    fn names(&self) -> Vec<&str> {
        self.fields.keys().map(String::as_str).collect()
    }

    /// Whether any field's printed value holds `text`.
    fn mentions(&self, text: &str) -> bool {
        self.fields.values().any(|value| value.contains(text))
    }
}

/// Every event logged on this thread while its guard lives.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<Logged>>>);

impl Log {
    /// Starts the capture. A call site another thread first reached while no subscriber listened
    /// is cached as uninteresting for every thread; rebuilding the cache once the capture listens
    /// makes it log here.
    fn capture(&self) -> DefaultGuard {
        let guard =
            tracing::subscriber::set_default(tracing_subscriber::registry().with(self.clone()));
        tracing::callsite::rebuild_interest_cache();
        guard
    }

    fn events(&self) -> Vec<Logged> {
        self.0.lock().unwrap().clone()
    }
}

impl<S: Subscriber> Layer<S> for Log {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        self.0.lock().unwrap().push(Logged {
            level: *event.metadata().level(),
            fields: fields.0,
        });
    }
}

#[derive(Default)]
struct Fields(BTreeMap<String, String>);

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.insert(field.name().to_owned(), format!("{value:?}"));
    }
}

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
    let log = Log::default();
    let guard = log.capture();
    world.send().await;
    for delay in RETRY_AFTER {
        world.advance(delay);
        world.send().await;
    }
    drop(guard);
    let given_up: Vec<Logged> = log
        .events()
        .into_iter()
        .filter(|event| event.field("gave_up") == Some("true"))
        .collect();
    let [line] = given_up.as_slice() else {
        panic!("one line gives the send up: {given_up:?}");
    };
    assert_eq!(line.level, Level::WARN);
    assert_eq!(line.field("channel"), Some("slack"));
    assert_eq!(line.field("reason"), Some("http 5xx"));
    assert_eq!(
        line.names(),
        ["channel", "gave_up", "message", "project", "reason"],
        "nothing else rides on the line"
    );
    assert!(!line.mentions("U0ALICE01"), "{line:?}");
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
    let log = Log::default();
    let guard = log.capture();
    world.send().await;
    drop(guard);
    let events = log.events();
    let [line] = events.as_slice() else {
        panic!("one line: {events:?}");
    };
    assert_eq!(line.level, Level::ERROR, "the operator is told");
    assert_eq!(line.field("channel"), Some("slack"));
    assert_eq!(line.field("reason"), Some("credentials"));
    assert_eq!(
        line.names(),
        ["channel", "message", "project", "reason"],
        "nothing else rides on the line"
    );
    assert!(!line.mentions("U0ALICE01"), "{line:?}");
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
            posted.push(yw_domain::notify::inbox_path(thread, message));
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

#[tokio::test]
async fn a_confirmed_channel_of_a_kind_the_server_does_not_send_on_is_given_no_send() {
    let world = World::new().await;
    let alice = world.env.alice.actor.member;
    world
        .confirmed(alice, ChannelKind::Slack, "U0ALICE01")
        .await;
    world
        .confirmed(alice, ChannelKind::Email, "alice@example.com")
        .await;
    let (_, message) = world
        .message(&world.env.bob, "alice", "Deploy now", Importance::Urgent)
        .await;
    world.advance(Duration::minutes(10));
    world.tick().await;
    let made = world.pending(alice, NotifySubject::Message(message)).await;
    let kinds =
        |sends: Vec<SendRecord>| sends.into_iter().map(|send| send.kind).collect::<Vec<_>>();
    assert_eq!(kinds(world.sends_of(made.id).await), [ChannelKind::Slack]);

    world.slack.answer([Err(failure(
        SendFailureKind::Transient,
        FailureReason::Timeout,
    ))]);
    world.send().await;
    world.tick().await;
    assert_eq!(
        kinds(world.sends_of(made.id).await),
        [ChannelKind::Slack],
        "the second sweep gives none either"
    );
    world.advance(RETRY_AFTER[0]);
    world.send().await;
    assert!(matches!(
        world.notification(made.id).await.unwrap().state,
        NotificationState::Done { .. }
    ));
    assert!(world.queue_is_empty().await);
}

#[tokio::test]
async fn a_send_left_on_a_kind_the_server_stopped_sending_on_is_dropped_and_its_notification_settles()
 {
    let world = World::new().await;
    let alice = world.env.alice.actor.member;
    world
        .confirmed(alice, ChannelKind::Slack, "U0ALICE01")
        .await;
    world
        .confirmed(alice, ChannelKind::Email, "alice@example.com")
        .await;
    let email = Arc::new(RecordingSender::new(ChannelKind::Email));
    let senders: [Arc<dyn ChannelSender>; 3] =
        [world.slack.clone(), world.telegram.clone(), email.clone()];
    let with_email = Dependencies {
        channels: Arc::new(ChannelRegistry::new(senders)),
        ..world.deps.clone()
    };
    let (_, message) = world
        .message(&world.env.bob, "alice", "Deploy now", Importance::Urgent)
        .await;
    world.advance(Duration::minutes(10));
    TickNotifications::new(&with_email).execute().await.unwrap();
    let made = world.pending(alice, NotifySubject::Message(message)).await;
    email.answer([Err(failure(
        SendFailureKind::Transient,
        FailureReason::Timeout,
    ))]);
    SendNotifications::new(&with_email).execute().await.unwrap();
    assert_eq!(world.slack.taken().len(), 1);
    assert!(
        world
            .pending_of(alice)
            .await
            .iter()
            .any(|n| n.id == made.id),
        "the mail waits for its retry"
    );

    world.advance(RETRY_AFTER[0]);
    world.pass().await;
    assert!(
        matches!(
            world.notification(made.id).await.unwrap().state,
            NotificationState::Done { .. }
        ),
        "the mail that can no longer go out leaves nothing waiting"
    );
    assert!(world.queue_is_empty().await);
}
