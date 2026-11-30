//! The Slack channel: the message it posts and how it reports each answer.

use dibs_app::ports::{ChannelSender, FailureReason, SendFailure};
use dibs_domain::notify::{ChannelAddress, ChannelKind, SendFailureKind};
use dibs_fake_endpoints::{FakeHttp, HttpAnswer, base_url, silent, unreachable};
use dibs_notify::{Secret, SlackSender};
use serde_json::Value;

use crate::support::{BASE, PATH, notice, notice_of, within_request_limit};

const TOKEN: &str = "xoxb-0000-made-up-token";

fn alice() -> ChannelAddress {
    ChannelAddress::parse(ChannelKind::Slack, "U0ALICE01").expect("a Slack member id")
}

fn sender(api: &str) -> SlackSender {
    SlackSender::new(api, Secret::new(TOKEN)).expect("a Slack sender")
}

fn text_of(slack: &FakeHttp) -> String {
    let requests = slack.requests();
    assert_eq!(requests.len(), 1, "one message posted");
    let body: Value = serde_json::from_slice(&requests[0].body).expect("a JSON body");
    body["text"].as_str().expect("a text").to_owned()
}

#[tokio::test]
async fn a_notice_is_posted_to_the_member_with_the_bot_token_and_its_subject_mentions_nobody() {
    let slack = FakeHttp::start(HttpAnswer::new(200, r#"{"ok":true}"#)).expect("an endpoint");

    let sent = sender(&slack.url())
        .send(&alice(), &notice("<!channel> & <@U1>"))
        .await;

    assert_eq!(sent, Ok(()));
    let requests = slack.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/chat.postMessage");
    assert_eq!(
        request.header("authorization"),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    let body: Value = serde_json::from_slice(&request.body).expect("a JSON body");
    assert_eq!(body["channel"], "U0ALICE01");
    assert_eq!(body["unfurl_links"], false);
    assert_eq!(body["unfurl_media"], false);
    let text = body["text"].as_str().expect("a text");
    assert!(
        text.contains("&lt;!channel&gt; &amp; &lt;@U1&gt;"),
        "the subject escaped: {text}"
    );
    assert!(!text.contains("<!channel>"), "{text}");
    assert!(!text.contains("<@U1>"), "{text}");
    assert!(text.contains(&format!("<{BASE}{PATH}|open>")), "{text}");
}

#[tokio::test]
async fn a_long_notice_is_fitted_after_escaping_and_cuts_no_escape_in_half() {
    let slack = FakeHttp::start(HttpAnswer::new(200, r#"{"ok":true}"#)).expect("an endpoint");

    let sent = sender(&slack.url())
        .send(&alice(), &notice_of(20, &"&".repeat(200)))
        .await;

    assert_eq!(sent, Ok(()));
    let text = text_of(&slack);
    assert!(
        text.chars().count() <= 3500,
        "{} characters",
        text.chars().count()
    );
    assert!(text.contains("&amp;"), "{text}");
    for (at, _) in text.match_indices('&') {
        let rest = &text[at..];
        assert!(
            ["&amp;", "&lt;", "&gt;"]
                .iter()
                .any(|entity| rest.starts_with(entity)),
            "a whole escape at {at}: {text}"
        );
    }
}

#[tokio::test]
async fn each_answer_of_slack_is_reported_as_transient_permanent_or_address_gone() {
    let gone = Err(SendFailure {
        kind: SendFailureKind::AddressGone,
        reason: FailureReason::UnknownAddress,
    });
    let credentials = Err(SendFailure {
        kind: SendFailureKind::Permanent,
        reason: FailureReason::Credentials,
    });
    let refused = Err(SendFailure {
        kind: SendFailureKind::Permanent,
        reason: FailureReason::Refused,
    });
    let rate_limited = Err(SendFailure {
        kind: SendFailureKind::Transient,
        reason: FailureReason::Http429,
    });
    let refusal = |error: &str| format!(r#"{{"ok":false,"error":"{error}"}}"#);
    let rows = [
        // the address is gone, in each of the words Slack says it with
        (200, refusal("user_not_found"), gone),
        (200, refusal("channel_not_found"), gone),
        (200, refusal("account_inactive"), gone),
        // the server's own token is refused, in each of the words Slack says it with
        (200, refusal("invalid_auth"), credentials),
        (200, refusal("not_authed"), credentials),
        (200, refusal("token_revoked"), credentials),
        // a rate limit said in the body is a rate limit too
        (200, refusal("ratelimited"), rate_limited),
        // any other refusal is given up
        (200, refusal("msg_too_long"), refused),
        // an answer that is not Slack's is given up
        (200, "<html>sign in</html>".to_owned(), refused),
        (429, String::new(), rate_limited),
        (
            503,
            String::new(),
            Err(SendFailure {
                kind: SendFailureKind::Transient,
                reason: FailureReason::Http5xx,
            }),
        ),
        (
            404,
            String::new(),
            Err(SendFailure {
                kind: SendFailureKind::Permanent,
                reason: FailureReason::Http4xx,
            }),
        ),
    ];
    for (status, body, expected) in rows {
        let slack = FakeHttp::start(HttpAnswer::new(status, &body)).expect("an endpoint");

        let sent = sender(&slack.url())
            .send(&alice(), &notice("billing"))
            .await;

        assert_eq!(sent, expected, "{status} {body}");
    }
}

#[tokio::test]
async fn slack_that_never_answers_is_a_transient_timeout_within_the_request_limit() {
    let api = base_url(silent().expect("a silent endpoint"));

    let sent = within_request_limit(sender(&api).send(&alice(), &notice("billing"))).await;

    assert_eq!(
        sent,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Timeout,
        })
    );
}

#[tokio::test]
async fn slack_that_refuses_the_connection_is_a_transient_refusal() {
    let api = base_url(unreachable().expect("an unused address"));

    let sent = sender(&api).send(&alice(), &notice("billing")).await;

    assert_eq!(
        sent,
        Err(SendFailure {
            kind: SendFailureKind::Transient,
            reason: FailureReason::Refused,
        })
    );
}
