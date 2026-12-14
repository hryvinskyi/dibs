//! Each kind of failure as GitHub shows it, read off the answer's status, body, headers and graph
//! errors, or off a call that got no answer: what the worker is told to do about it.

use std::time::Duration;

use yw_app::ports::{BoardCatalog, RefusedReason, Tracker, TrackerError};
use yw_domain::ids::ItemId;
use yw_domain::tracker::CommentMarker;
use yw_fake_endpoints::{FakeHttp, HttpAnswer, base_url, silent, unreachable};

use crate::support::{ALICE, GitHub, NOW, at, board, graph_error, login, token, tracker_at};

fn marker() -> CommentMarker {
    CommentMarker::close(ItemId(7))
}

/// The failure of a read of issue 1's comments when GitHub answers `answer`.
async fn read_failing_with(answer: HttpAnswer) -> TrackerError {
    let github = GitHub::new();
    github
        .fake
        .open_issue("acme/widgets", "alice", "Fix it", "");
    github.fake.then_answer(answer);
    github
        .tracker
        .find_marked_comment(&token(ALICE), &at(1), &marker(), &login("alice"))
        .await
        .unwrap_err()
}

#[tokio::test]
async fn the_secondary_limit_is_known_by_its_message_with_no_wait_named() {
    let failure = read_failing_with(HttpAnswer::new(
        403,
        r#"{"message":"You have exceeded a secondary rate limit. Please wait a few minutes before you try again."}"#,
    ))
    .await;
    assert_eq!(
        failure,
        TrackerError::RateLimited {
            retry_after: None,
            secondary: true
        }
    );
}

#[tokio::test]
async fn the_secondary_limit_is_known_by_its_status_and_retry_after() {
    let failure = read_failing_with(
        HttpAnswer::new(429, r#"{"message":"Too many requests"}"#).with_header("retry-after", "90"),
    )
    .await;
    assert_eq!(
        failure,
        TrackerError::RateLimited {
            retry_after: Some(time::Duration::seconds(90)),
            secondary: true
        }
    );
}

#[tokio::test]
async fn the_spent_allowance_waits_until_its_reset() {
    let reset = (NOW.unix_timestamp() + 600).to_string();
    let failure = read_failing_with(
        HttpAnswer::new(
            403,
            r#"{"message":"API rate limit exceeded for user ID 1."}"#,
        )
        .with_header("x-ratelimit-remaining", "0")
        .with_header("x-ratelimit-reset", &reset),
    )
    .await;
    assert_eq!(
        failure,
        TrackerError::RateLimited {
            retry_after: Some(time::Duration::seconds(600)),
            secondary: false
        }
    );
}

#[tokio::test]
async fn a_403_saying_the_token_may_not_is_the_tokens_missing_permission() {
    let failure = read_failing_with(HttpAnswer::new(
        403,
        r#"{"message":"Resource not accessible by personal access token"}"#,
    ))
    .await;
    assert_eq!(
        failure,
        TrackerError::TokenRefused(RefusedReason::MissingPermission)
    );
}

#[tokio::test]
async fn a_graph_answer_lacking_scopes_is_the_tokens_missing_permission() {
    let github = GitHub::new();
    github.fake.then_graphql(graph_error(
        "INSUFFICIENT_SCOPES",
        "Your token has not been granted the required scopes to execute this query.",
    ));
    let failure = github
        .tracker
        .board(&token(ALICE), &board())
        .await
        .unwrap_err();
    assert_eq!(
        failure,
        TrackerError::TokenRefused(RefusedReason::MissingPermission)
    );
}

#[tokio::test]
async fn a_token_github_refuses_is_refused_as_a_token() {
    let github = GitHub::new();
    github
        .fake
        .open_issue("acme/widgets", "alice", "Fix it", "");
    let unknown = "ghp_unknownMadeUpToken0000000000000000u";
    let failure = github
        .tracker
        .comment(&token(unknown), &at(1), "Done.", &marker())
        .await
        .unwrap_err();
    assert_eq!(failure, TrackerError::TokenRefused(RefusedReason::Refused));
}

#[tokio::test]
async fn a_validation_refusal_is_refused_for_good_with_githubs_reason() {
    let failure = read_failing_with(HttpAnswer::new(
        422,
        r#"{"message":"Validation Failed","errors":[{"code":"invalid"}]}"#,
    ))
    .await;
    assert!(
        matches!(&failure, TrackerError::Refused { reason } if reason.contains("Validation Failed")),
        "{failure:?}"
    );
}

#[tokio::test]
async fn a_server_fault_is_transient() {
    let failure =
        read_failing_with(HttpAnswer::new(503, r#"{"message":"Service Unavailable"}"#)).await;
    assert!(
        matches!(failure, TrackerError::Transient { .. }),
        "{failure:?}"
    );
}

#[tokio::test]
async fn a_github_nobody_answers_for_is_transient() {
    let clock = std::sync::Arc::new(yw_app::fakes::FixedClock::new(NOW));
    let tracker = tracker_at(
        &base_url(unreachable().unwrap()),
        Duration::from_secs(1),
        &clock,
    );
    let failure = tracker
        .find_marked_comment(&token(ALICE), &at(1), &marker(), &login("alice"))
        .await
        .unwrap_err();
    assert!(
        matches!(failure, TrackerError::Transient { .. }),
        "{failure:?}"
    );
}

#[tokio::test]
async fn a_read_whose_answer_comes_too_late_is_transient() {
    let clock = std::sync::Arc::new(yw_app::fakes::FixedClock::new(NOW));
    let tracker = tracker_at(
        &base_url(silent().unwrap()),
        Duration::from_millis(300),
        &clock,
    );
    let failure = tracker
        .find_marked_comment(&token(ALICE), &at(1), &marker(), &login("alice"))
        .await
        .unwrap_err();
    assert!(
        matches!(failure, TrackerError::Transient { .. }),
        "{failure:?}"
    );
}

#[tokio::test]
async fn a_write_whose_answer_comes_too_late_may_have_landed() {
    let github = GitHub::with_total(Duration::from_millis(300));
    github
        .fake
        .open_issue("acme/widgets", "alice", "Fix it", "");
    github.fake.stall_next_write(Duration::from_secs(2));
    let failure = github
        .tracker
        .comment(&token(ALICE), &at(1), "Done.", &marker())
        .await
        .unwrap_err();
    assert_eq!(failure, TrackerError::TimedOut);
}

#[tokio::test]
async fn a_next_page_on_another_host_is_not_followed_with_the_token() {
    let github = GitHub::new();
    let elsewhere = FakeHttp::start(HttpAnswer::new(200, "[]")).unwrap();
    github
        .fake
        .open_issue("acme/widgets", "alice", "Fix it", "");
    github
        .fake
        .then_answer(HttpAnswer::new(200, "[]").with_header(
            "link",
            &format!(
                "<{}/repos/acme/widgets/issues/1/comments?page=2>; rel=\"next\"",
                elsewhere.url()
            ),
        ));
    let failure = github
        .tracker
        .find_marked_comment(&token(ALICE), &at(1), &marker(), &login("alice"))
        .await
        .unwrap_err();
    assert!(
        matches!(failure, TrackerError::Transient { .. }),
        "{failure:?}"
    );
    assert!(
        elsewhere.requests().is_empty(),
        "the other host got nothing"
    );
}
