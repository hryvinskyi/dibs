//! The Telegram channel: the message it sends, how it reports each answer, and the messages its
//! bot reads.

use dibs_app::ports::{ChannelSender, FailureReason, LinkInbox, LinkUpdate, SendFailure};
use dibs_domain::notify::{ChannelAddress, ChannelKind, SendFailureKind};
use dibs_fake_endpoints::{FakeHttp, HttpAnswer, HttpRequest, base_url, silent, unreachable};
use dibs_notify::{Secret, TelegramBot};
use serde_json::Value;
use time::macros::datetime;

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

fn batch(updates: &str) -> HttpAnswer {
    HttpAnswer::new(200, &format!(r#"{{"ok":true,"result":[{updates}]}}"#))
}

fn offset_of(request: &HttpRequest) -> Value {
    let asked: Value = serde_json::from_slice(&request.body).expect("a JSON body");
    asked["offset"].clone()
}

#[tokio::test]
async fn the_inbox_reads_until_telegram_has_nothing_more_so_every_message_it_hands_out_is_confirmed()
 {
    let telegram = FakeHttp::start(batch("")).expect("an endpoint");
    telegram.then_answer(batch(
        r#"{"update_id":10,"message":{"message_id":1,"date":1772442000,"chat":{"id":4242,"type":"private"},"text":"/start ABCDEFGHJK"}},
            {"update_id":11,"message":{"message_id":2,"date":1772442060,"chat":{"id":-1001234,"type":"supergroup"},"text":"/start KLMNPQRSTU"}},
            {"update_id":12,"message":{"message_id":3,"date":1772442120,"chat":{"id":4242,"type":"private"}}}"#,
    ));
    telegram.then_answer(batch(
        r#"{"update_id":13,"message":{"message_id":4,"date":1772442180,"chat":{"id":5151,"type":"private"},"text":"hello"}},
            {"update_id":14,"message":{"message_id":5,"chat":{"id":5151,"type":"private"},"text":"/start ABCDEFGHJK"}}"#,
    ));
    let inbox = bot(&telegram.url()).inbox();

    let first = inbox.updates().await;

    assert_eq!(
        first,
        Ok(vec![
            LinkUpdate {
                chat: chat(),
                private: true,
                text: "/start ABCDEFGHJK".to_owned(),
                sent_at: datetime!(2026-03-02 09:00:00 UTC),
            },
            LinkUpdate {
                chat: ChannelAddress::parse(ChannelKind::Telegram, "-1001234").expect("a chat id"),
                private: false,
                text: "/start KLMNPQRSTU".to_owned(),
                sent_at: datetime!(2026-03-02 09:01:00 UTC),
            },
            LinkUpdate {
                chat: ChannelAddress::parse(ChannelKind::Telegram, "5151").expect("a chat id"),
                private: true,
                text: "hello".to_owned(),
                sent_at: datetime!(2026-03-02 09:03:00 UTC),
            },
        ]),
        "every batch read in one call is handed out, each sent when its date says; a message with no date is read past"
    );
    let requests = telegram.requests();
    assert_eq!(
        requests
            .iter()
            .map(|request| request.path.clone())
            .collect::<Vec<_>>(),
        vec![format!("/bot{TOKEN}/getUpdates"); 3]
    );
    assert_eq!(
        requests.iter().map(offset_of).collect::<Vec<_>>(),
        [0, 13, 15],
        "each read starts past every update read before, a textless and a dateless one too; the last, empty one confirms them all"
    );
    let asked: Value = serde_json::from_slice(&requests[2].body).expect("a JSON body");
    assert_eq!(asked["timeout"], 0);
    assert_eq!(asked["allowed_updates"], serde_json::json!(["message"]));

    let second = inbox.updates().await;

    assert_eq!(second, Ok(Vec::new()));
    let requests = telegram.requests();
    assert_eq!(requests.len(), 4, "a read that finds nothing reads once");
    assert_eq!(offset_of(&requests[3]), 15);
}

#[tokio::test]
async fn an_inbox_that_keeps_receiving_reads_at_most_five_times_in_one_call() {
    let telegram = FakeHttp::start(batch(
        r#"{"update_id":20,"message":{"message_id":1,"date":1772442000,"chat":{"id":4242,"type":"private"},"text":"hello"}}"#,
    ))
    .expect("an endpoint");

    let read = bot(&telegram.url()).inbox().updates().await;

    assert_eq!(read.map(|updates| updates.len()), Ok(5));
    assert_eq!(telegram.requests().len(), 5);
}

#[tokio::test]
async fn a_failed_confirming_read_still_hands_out_what_was_read() {
    let telegram = FakeHttp::start(HttpAnswer::new(502, "")).expect("an endpoint");
    telegram.then_answer(batch(
        r#"{"update_id":10,"message":{"message_id":1,"date":1772442000,"chat":{"id":4242,"type":"private"},"text":"/start ABCDEFGHJK"}}"#,
    ));

    let read = bot(&telegram.url()).inbox().updates().await;

    assert_eq!(
        read,
        Ok(vec![LinkUpdate {
            chat: chat(),
            private: true,
            text: "/start ABCDEFGHJK".to_owned(),
            sent_at: datetime!(2026-03-02 09:00:00 UTC),
        }])
    );
    let requests = telegram.requests();
    assert_eq!(requests.len(), 2, "the confirming read was tried");
    assert_eq!(offset_of(&requests[1]), 11);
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
