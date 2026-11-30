//! A member's outside channels through the routes, against stand-ins for Slack, Telegram and a
//! mail server: a code reaches the address it confirms, Telegram links the chat its bot hears the
//! code from, a kind the server has no bot or mail account for is refused, and a raised message
//! nobody saw reaches the member's chat once, linking to where it waits.

use axum::http::StatusCode;
use serde_json::{Value, json};
use time::Duration;

use dibs_app::ports::Clock;
use dibs_domain::member::Role;
use dibs_server::config::NotifyConfig;

use crate::support::{BOT_NAME, Endpoints, PUBLIC_URL, Person, World, assert_error, code_in};

/// The channel of `kind` in the caller's list.
async fn channel(world: &World, who: &Person, kind: &str) -> Value {
    let listed = world.get(who, "/v1/me/notify").await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    listed.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["kind"] == kind)
        .cloned()
        .unwrap_or(Value::Null)
}

/// Links chat 4242 as `who`'s Telegram channel: the code the route hands out, sent to the bot.
async fn link_telegram(world: &World, endpoints: &Endpoints, who: &Person) {
    let set = world.put(who, "/v1/me/notify/telegram", json!({})).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    let start = format!("/start {}", set.body["code"].as_str().unwrap());
    endpoints.telegram_receives(world.fakes.clock.now(), &[(4242, &start)]);
    world.app.take_channel_links.execute().await.unwrap();
}

#[tokio::test]
async fn telegram_links_the_private_chat_its_bot_hears_the_code_from() {
    let (world, endpoints) = World::with_channels().await;
    let alice = world.project("acme", "alice").await;
    let set = world.put(&alice, "/v1/me/notify/telegram", json!({})).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    assert_eq!(set.body["state"], "pending");
    assert_eq!(set.body["bot"], BOT_NAME);
    assert!(set.body["expires_at"].is_string(), "{}", set.body);
    let code = set.body["code"].as_str().unwrap();
    assert_eq!(
        channel(&world, &alice, "telegram").await["state"],
        "pending"
    );

    let start = format!("/start {code}");
    endpoints.telegram_receives(
        world.fakes.clock.now(),
        &[(777, "/start ABCDEFGHJK"), (4242, &start)],
    );
    world.app.take_channel_links.execute().await.unwrap();

    let linked = channel(&world, &alice, "telegram").await;
    assert_eq!(linked["state"], "confirmed", "{linked}");
    assert_eq!(linked["address"], "4242", "{linked}");
    let replies = endpoints.telegram_sent();
    assert_eq!(replies.len(), 2, "{replies:?}");
    assert_eq!(replies[0].0, 777);
    assert!(replies[0].1.contains("not valid"), "{replies:?}");
    assert_eq!(replies[1].0, 4242);
    assert!(replies[1].1.starts_with("Linked"), "{replies:?}");
}

#[tokio::test]
async fn slack_receives_the_code_that_confirms_the_channel_and_nothing_else() {
    let (world, endpoints) = World::with_channels().await;
    let alice = world.project("acme", "alice").await;
    let set = world
        .put(
            &alice,
            "/v1/me/notify/slack",
            json!({"address": "U0ALICE01"}),
        )
        .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    assert_eq!(set.body["state"], "pending");
    assert!(set.body.get("code").is_none(), "{}", set.body);
    let sent = endpoints.slack_sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "U0ALICE01");
    let code = code_in(&sent[0].1);

    let wrong = world
        .post(
            &alice,
            "/v1/me/notify/confirm",
            json!({"code": "ABCDEFGHJK"}),
        )
        .await;
    assert_error(&wrong, StatusCode::UNPROCESSABLE_ENTITY, "confirm_wrong");
    assert_eq!(wrong.body["error"]["details"]["left"], 4, "{}", wrong.body);

    let confirmed = world
        .post(&alice, "/v1/me/notify/confirm", json!({"code": code}))
        .await;
    assert_eq!(confirmed.status, StatusCode::OK, "{}", confirmed.body);
    assert_eq!(
        confirmed.body,
        json!({"kind": "slack", "state": "confirmed"})
    );
    let listed = channel(&world, &alice, "slack").await;
    assert_eq!(listed["state"], "confirmed", "{listed}");
    assert_eq!(listed["address"], "U0ALICE01", "{listed}");

    let removed = world.delete(&alice, "/v1/me/notify/slack").await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.body);
    assert_eq!(
        channel(&world, &alice, "slack").await,
        json!({"kind": "slack", "offered": true, "state": "none"})
    );
}

#[tokio::test]
async fn the_mail_server_receives_the_code_that_confirms_an_email_channel() {
    let (world, endpoints) = World::with_channels().await;
    let alice = world.project("acme", "alice").await;
    let set = world
        .put(
            &alice,
            "/v1/me/notify/email",
            json!({"address": "alice@example.com"}),
        )
        .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    let mails = endpoints.smtp.mails();
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert_eq!(mails[0].to, ["alice@example.com"]);
    let code = code_in(mails[0].data.split("\r\n\r\n").nth(1).unwrap());

    let confirmed = world
        .post(&alice, "/v1/me/notify/confirm", json!({"code": code}))
        .await;
    assert_eq!(confirmed.status, StatusCode::OK, "{}", confirmed.body);
    assert_eq!(confirmed.body["kind"], "email");
}

#[tokio::test]
async fn a_kind_the_server_has_no_bot_for_is_refused() {
    let endpoints = Endpoints::start();
    let world = World::with_notify(&NotifyConfig {
        slack: None,
        ..endpoints.config()
    })
    .await;
    let alice = world.project("acme", "alice").await;

    let refused = world
        .put(
            &alice,
            "/v1/me/notify/slack",
            json!({"address": "U0ALICE01"}),
        )
        .await;
    assert_error(&refused, StatusCode::CONFLICT, "channel_unavailable");
    assert!(endpoints.slack.requests().is_empty());
    let listed = world.get(&alice, "/v1/me/notify").await;
    assert_eq!(
        listed.body,
        json!({"channels": [
            {"kind": "telegram", "offered": true, "state": "none"},
            {"kind": "email", "offered": true, "state": "none"},
        ]})
    );

    let unknown = world
        .put(&alice, "/v1/me/notify/pager", json!({"address": "1"}))
        .await;
    assert_error(&unknown, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test]
async fn an_urgent_message_nobody_saw_for_ten_minutes_reaches_the_linked_chat_once() {
    let (world, endpoints) = World::with_channels().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    link_telegram(&world, &endpoints, &alice).await;
    let linked = endpoints.telegram_sent().len();

    let started = world
        .post(
            &bob,
            "/v1/threads",
            json!({
                "subject": "Staging is down", "to": ["alice"], "label": "laptop/mcp",
                "body": "Hold every deploy.", "importance": "urgent",
            }),
        )
        .await;
    assert_eq!(started.status, StatusCode::CREATED, "{}", started.body);
    let thread = started.body["thread"]["id"].as_u64().unwrap();
    let message = started.body["message"]["id"].as_u64().unwrap();

    world.fakes.clock.advance(Duration::minutes(10));
    world.app.tick_notifications.execute().await.unwrap();
    world.app.send_notifications.execute().await.unwrap();

    let sent = endpoints.telegram_sent();
    assert_eq!(sent.len(), linked + 1, "{sent:?}");
    let (chat, text) = &sent[linked];
    assert_eq!(*chat, 4242);
    for part in [
        "acme".to_owned(),
        "bob".to_owned(),
        "Staging is down".to_owned(),
        format!("{PUBLIC_URL}/ui/inbox/{thread}#m-{message}"),
    ] {
        assert!(text.contains(&part), "{part} in {text}");
    }
    assert!(!text.contains("Hold every deploy"), "{text}");

    world.fakes.clock.advance(Duration::minutes(1));
    world.app.tick_notifications.execute().await.unwrap();
    world.app.send_notifications.execute().await.unwrap();
    assert_eq!(endpoints.telegram_sent().len(), linked + 1);
}
