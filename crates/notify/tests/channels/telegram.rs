//! The Telegram channel: the message it sends, how it reports each answer, and the messages its
//! bot reads.

use dibs_app::ports::{ChannelSender, FailureReason, LinkInbox, LinkUpdate, SendFailure};
use dibs_domain::notify::{ChannelAddress, ChannelKind, SendFailureKind};
use dibs_fake_endpoints::{FakeHttp, HttpAnswer, base_url, silent, unreachable};
use dibs_notify::{Secret, TelegramBot};
use serde_json::Value;

use crate::support::{BASE, PATH, notice, notice_of, within_request_limit};

const TOKEN: &str = "123456789:AAmadeUpTokenForTestsOnly_abcdefghij";

fn chat() -> ChannelAddress {
    ChannelAddress::parse(ChannelKind::Telegram, "4242").expect("a chat id")
}

fn bot(api: &str) -> TelegramBot {
    TelegramBot::new(api, Secret::new(TOKEN), "dibs_example_bot".to_owned()).expect("a bot")
}

fn ok() -> HttpAnswer {
    HttpAnswer::new(200, r#"{"ok":true,"result":{}}"#)
}

#[tokio::test]
async fn a_notice_is_sent_as_plain_text_to_the_chat_with_the_token_in_the_path() {
    let telegram = FakeHttp::start(ok()).expect("an endpoint");

    let sent = bot(&telegram.url())
        .sender()
        .send(&chat(), &notice("<b>billing</b> & co"))
        .await;

    assert_eq!(sent, Ok(()));
    let requests = telegram.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, format!("/bot{TOKEN}/sendMessage"));
    let body: Value = serde_json::from_slice(&request.body).expect("a JSON body");
    assert_eq!(body["chat_id"], 4242);
    assert_eq!(body["link_preview_options"]["is_disabled"], true);
    assert!(body.get("parse_mode").is_none(), "{body}");
    let text = body["text"].as_str().expect("a text");
    assert!(text.contains("<b>billing</b> & co"), "{text}");
    assert!(text.contains(&format!("{BASE}{PATH}")), "{text}");
}

#[tokio::test]
async fn a_notice_of_twenty_long_subjects_arrives_as_one_text_telegram_accepts() {
    let telegram = FakeHttp::start(ok()).expect("an endpoint");

    let sent = bot(&telegram.url())
        .sender()
        .send(&chat(), &notice_of(20, &"s".repeat(200)))
        .await;

    assert_eq!(sent, Ok(()));
    let requests = telegram.requests();
    assert_eq!(requests.len(), 1);
    let body: Value = serde_json::from_slice(&requests[0].body).expect("a JSON body");
    let text = body["text"].as_str().expect("a text");
    assert!(
        text.chars().count() <= 4096,
        "{} characters",
        text.chars().count()
    );
}

#[tokio::test]
async fn each_answer_of_telegram_is_reported_as_transient_permanent_or_address_gone() {
    let gone = Err(SendFailure {
        kind: SendFailureKind::AddressGone,
        reason: FailureReason::UnknownAddress,
    });
    let refusal = |status: u16, description: &str| {
        format!(r#"{{"ok":false,"error_code":{status},"description":"{description}"}}"#)
    };
    let rows = [
        (
            429,
            refusal(429, "Too Many Requests: retry after 5"),
            Err(SendFailure {
                kind: SendFailureKind::Transient,
                reason: FailureReason::Http429,
            }),
        ),
        (
            502,
            String::new(),
            Err(SendFailure {
                kind: SendFailureKind::Transient,
                reason: FailureReason::Http5xx,
            }),
        ),
        (
            401,
            refusal(401, "Unauthorized"),
            Err(SendFailure {
                kind: SendFailureKind::Permanent,
                reason: FailureReason::Credentials,
            }),
        ),
        // the member blocked the bot, or left the chat
        (
            403,
            refusal(403, "Forbidden: bot was blocked by the user"),
            gone,
        ),
        (400, refusal(400, "Bad Request: chat not found"), gone),
        // any other bad request is given up, and the channel stays
        (
            400,
            refusal(400, "Bad Request: message is too long"),
            Err(SendFailure {
                kind: SendFailureKind::Permanent,
                reason: FailureReason::Http4xx,
            }),
        ),
    ];
    for (status, body, expected) in rows {
        let telegram = FakeHttp::start(HttpAnswer::new(status, &body)).expect("an endpoint");

        let sent = bot(&telegram.url())
            .sender()
            .send(&chat(), &notice("billing"))
            .await;

        assert_eq!(sent, expected, "{status} {body}");
        assert!(!format!("{sent:?}").contains(TOKEN), "{sent:?}");
    }
}

#[tokio::test]
async fn telegram_that_never_answers_is_a_transient_timeout_that_names_no_token() {
    let api = base_url(silent().expect("a silent endpoint"));

    let sent = within_request_limit(bot(&api).sender().send(&chat(), &notice("billing"))).await;

    assert_eq!(
        sent,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Timeout,
        })
    );
    assert!(!format!("{sent:?}").contains(TOKEN), "{sent:?}");
}

#[tokio::test]
async fn telegram_that_refuses_the_connection_is_a_transient_refusal_that_names_no_token() {
    let api = base_url(unreachable().expect("an unused address"));

    let sent = bot(&api).sender().send(&chat(), &notice("billing")).await;

    assert_eq!(
        sent,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Refused,
        })
    );
    assert!(!format!("{sent:?}").contains(TOKEN), "{sent:?}");
}

#[tokio::test]
async fn the_inbox_reads_each_message_once_and_tells_a_private_chat_from_a_group() {
    let telegram =
        FakeHttp::start(HttpAnswer::new(200, r#"{"ok":true,"result":[]}"#)).expect("an endpoint");
    telegram.then_answer(HttpAnswer::new(
        200,
        r#"{"ok":true,"result":[
            {"update_id":10,"message":{"message_id":1,"chat":{"id":4242,"type":"private"},"text":"/start ABCDEFGHJK"}},
            {"update_id":11,"message":{"message_id":2,"chat":{"id":-1001234,"type":"supergroup"},"text":"/start KLMNPQRSTU"}},
            {"update_id":12,"message":{"message_id":3,"chat":{"id":4242,"type":"private"}}}
        ]}"#,
    ));
    let inbox = bot(&telegram.url()).inbox();

    let first = inbox.updates().await;
    let second = inbox.updates().await;

    assert_eq!(
        first,
        Ok(vec![
            LinkUpdate {
                chat: chat(),
                private: true,
                text: "/start ABCDEFGHJK".to_owned(),
            },
            LinkUpdate {
                chat: ChannelAddress::parse(ChannelKind::Telegram, "-1001234").expect("a chat id"),
                private: false,
                text: "/start KLMNPQRSTU".to_owned(),
            },
        ])
    );
    assert_eq!(second, Ok(Vec::new()));
    let requests = telegram.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].path, format!("/bot{TOKEN}/getUpdates"));
    let asked: Value = serde_json::from_slice(&requests[1].body).expect("a JSON body");
    assert_eq!(
        asked["offset"], 13,
        "past every update read, a textless one too"
    );
    assert_eq!(asked["timeout"], 0);
    assert_eq!(asked["allowed_updates"], serde_json::json!(["message"]));
}

#[tokio::test]
async fn a_failed_read_of_the_inbox_is_reported_and_not_taken_for_no_messages() {
    let telegram = FakeHttp::start(HttpAnswer::new(502, "")).expect("an endpoint");

    let read = bot(&telegram.url()).inbox().updates().await;

    assert_eq!(
        read,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Http5xx,
        })
    );
}
