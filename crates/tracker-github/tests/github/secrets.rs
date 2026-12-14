//! No byte of a token reaches what the adapter returns: every failure it answers after a call made
//! with a made-up token, whatever GitHub answered and also when its answer quotes the token, is
//! written out in full, with every error it was caused by, and holds none of it.

use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use yw_app::fakes::FixedClock;
use yw_app::ports::{BoardCatalog, TokenVerifier, Tracker};
use yw_domain::ids::ItemId;
use yw_domain::tracker::{CloseReason, CommentMarker};
use yw_fake_endpoints::{FakeGitHub, HttpAnswer, base_url, silent, unreachable};

use crate::support::{NOW, at, board, graph_error, login, token, tracker_at};

const SECRET: &str = "ghp_madeUpSecretForTheLeakTest0123456789";

/// The error written out as a person and as a developer read it, with every error behind it.
fn written(error: &dyn Error) -> String {
    let mut text = format!("{error} {error:?}");
    let mut cause = error.source();
    while let Some(next) = cause {
        text.push_str(&format!(" {next} {next:?}"));
        cause = next.source();
    }
    text
}

fn answers() -> Vec<HttpAnswer> {
    vec![
        HttpAnswer::new(401, r#"{"message":"Bad credentials"}"#),
        HttpAnswer::new(
            403,
            r#"{"message":"Resource not accessible by personal access token"}"#,
        ),
        HttpAnswer::new(
            403,
            r#"{"message":"You have exceeded a secondary rate limit."}"#,
        )
        .with_header("retry-after", "60"),
        HttpAnswer::new(404, r#"{"message":"Not Found"}"#),
        HttpAnswer::new(
            422,
            &format!(r#"{{"message":"Validation Failed for Authorization: Bearer {SECRET}"}}"#),
        ),
        HttpAnswer::new(500, &format!("<html>proxy error, token {SECRET}</html>")),
        HttpAnswer::new(200, "not json"),
    ]
}

#[tokio::test]
async fn no_failure_of_any_call_carries_the_token() {
    let clock = Arc::new(FixedClock::new(NOW));
    let fake = FakeGitHub::start().unwrap();
    fake.user(SECRET, "alice", Some("repo, project"));
    fake.open_issue("acme/widgets", "alice", "Fix it", "");
    let tracker = tracker_at(&fake.url(), Duration::from_millis(300), &clock);
    let secret = token(SECRET);
    let marker = CommentMarker::close(ItemId(1));
    let mut failures = Vec::new();
    for answer in answers() {
        // A comment answered 2xx was posted, whatever its body says.
        fake.then_answer(answer.clone());
        if let Err(failure) = tracker.comment(&secret, &at(1), "Done.", &marker).await {
            failures.push(written(&failure));
        }
        fake.then_answer(answer.clone());
        failures.push(written(
            &tracker
                .close(&secret, &at(1), CloseReason::Completed)
                .await
                .unwrap_err(),
        ));
        fake.then_answer(answer);
        failures.push(written(&tracker.whoami(&secret).await.unwrap_err()));
    }
    fake.then_graphql(graph_error("FORBIDDEN", &format!("token {SECRET} may not")));
    failures.push(written(
        &tracker.board(&secret, &board()).await.unwrap_err(),
    ));
    fake.stall_next_write(Duration::from_secs(2));
    failures.push(written(
        &tracker
            .comment(&secret, &at(1), "Done.", &marker)
            .await
            .unwrap_err(),
    ));
    for address in [silent().unwrap(), unreachable().unwrap()] {
        let elsewhere = tracker_at(&base_url(address), Duration::from_millis(300), &clock);
        failures.push(written(
            &elsewhere
                .find_marked_comment(&secret, &at(1), &marker, &login("alice"))
                .await
                .unwrap_err(),
        ));
        failures.push(written(&elsewhere.whoami(&secret).await.unwrap_err()));
    }
    assert_eq!(failures.len(), 3 * 7 - 1 + 2 + 4);
    for failure in &failures {
        assert!(!failure.contains(SECRET), "{failure}");
        assert!(!failure.contains("madeUpSecret"), "{failure}");
    }
    let sent = fake.requests();
    assert!(
        sent.iter()
            .any(|request| request.header("authorization") == Some(&format!("Bearer {SECRET}"))),
        "the token was sent where it belongs"
    );
}
