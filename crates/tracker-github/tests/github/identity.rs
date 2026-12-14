//! Whom a token signs in as: its login, and its scopes as GitHub reports them for a classic token,
//! none for a fine-grained one; a token GitHub refuses is told apart from a GitHub that cannot be
//! asked.

use yw_app::ports::{TokenVerifier, VerifyError};
use yw_fake_endpoints::HttpAnswer;

use crate::support::{ALICE, BOB, GitHub, login, token};

#[tokio::test]
async fn a_classic_token_answers_its_login_and_its_scopes_and_is_sent_as_a_bearer() {
    let github = GitHub::new();
    let verified = github.tracker.whoami(&token(ALICE)).await.unwrap();
    assert_eq!(verified.login, login("alice"));
    assert_eq!(
        verified.scopes,
        Some(vec!["repo".to_owned(), "project".to_owned()])
    );
    let [asked] = github.sent("GET", "/user").try_into().unwrap();
    assert_eq!(
        asked.header("authorization"),
        Some(format!("Bearer {ALICE}").as_str())
    );
}

#[tokio::test]
async fn a_classic_token_with_no_scope_reports_an_empty_list_not_none() {
    let github = GitHub::new();
    let narrow = "ghp_narrowMadeUpToken00000000000000000n";
    github.fake.user(narrow, "carol", Some(""));
    let verified = github.tracker.whoami(&token(narrow)).await.unwrap();
    assert_eq!(verified.scopes, Some(Vec::new()));
}

#[tokio::test]
async fn a_fine_grained_token_reports_no_scopes() {
    let github = GitHub::new();
    let fine = "github_pat_fineMadeUpToken000000000000f";
    github.fake.user(fine, "bob", None);
    let verified = github.tracker.whoami(&token(fine)).await.unwrap();
    assert_eq!(verified.login, login("bob"));
    assert_eq!(verified.scopes, None);
}

#[tokio::test]
async fn a_token_github_refuses_is_refused() {
    let github = GitHub::new();
    let unknown = "ghp_unknownMadeUpToken0000000000000000u";
    let refused = github.tracker.whoami(&token(unknown)).await;
    assert!(matches!(refused, Err(VerifyError::Refused)), "{refused:?}");
}

#[tokio::test]
async fn a_failing_or_limited_github_is_unreachable_not_a_refusal() {
    let github = GitHub::new();
    github
        .fake
        .then_answer(HttpAnswer::new(502, r#"{"message":"Server Error"}"#));
    let failed = github.tracker.whoami(&token(BOB)).await;
    assert!(
        matches!(failed, Err(VerifyError::Unreachable(_))),
        "{failed:?}"
    );
    github.fake.then_answer(
        HttpAnswer::new(
            403,
            r#"{"message":"You have exceeded a secondary rate limit."}"#,
        )
        .with_header("retry-after", "60"),
    );
    let limited = github.tracker.whoami(&token(BOB)).await;
    assert!(
        matches!(limited, Err(VerifyError::Unreachable(_))),
        "{limited:?}"
    );
}
