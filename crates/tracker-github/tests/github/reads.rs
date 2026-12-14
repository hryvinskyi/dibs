//! The reads of the ingest and the forge: issues and comments since a time, pull requests among
//! them marked as such; a read sent with the version tag it holds and answered unchanged; the
//! allowance each answer reports; deployments and their statuses; whether one commit is in
//! another; a merged pull request's merge commit; a comment on a pull request.

use serde_json::json;
use time::macros::datetime;

use yw_app::ports::{
    Conditional, DeploymentState, Etag, IssueListing, IssueState, ListedState, TrackerForge,
    TrackerIngest,
};
use yw_domain::ids::ItemId;
use yw_domain::radar::CommitSha;
use yw_domain::tracker::{CommentMarker, IssueNumber};
use yw_fake_endpoints::HttpAnswer;

use crate::support::{ALICE, GitHub, NOW, REPO, at, board, graph, login, repo, token};

fn all_since(since: time::OffsetDateTime) -> IssueListing {
    IssueListing {
        state: ListedState::All,
        since: Some(since),
    }
}

fn changed<T: std::fmt::Debug>(read: Conditional<T>) -> T {
    match read {
        Conditional::Changed { value, .. } => value,
        Conditional::Unchanged => panic!("an unchanged answer"),
    }
}

#[tokio::test]
async fn the_issues_listing_marks_the_pull_requests_it_holds() {
    let github = GitHub::new();
    github.fake.open_issue(REPO, "alice", "Fix it", "Steps");
    github
        .fake
        .open_pull_request(REPO, "bob", "Fix it for real");
    github.fake.close_issue(REPO, 1);
    let issues = changed(
        github
            .tracker
            .issues(
                &token(ALICE),
                &repo(),
                &all_since(NOW - time::Duration::hours(1)),
                None,
            )
            .await
            .unwrap()
            .value,
    );
    let mut by_number: Vec<_> = issues
        .iter()
        .map(|issue| (issue.number.get(), issue))
        .collect();
    by_number.sort_by_key(|(number, _)| *number);
    let [(1, issue), (2, pull)] = by_number.as_slice() else {
        panic!("{issues:?}");
    };
    assert!(!issue.pull_request);
    assert_eq!(issue.state, IssueState::Closed);
    assert_eq!(issue.title, "Fix it");
    assert_eq!(issue.body, "Steps");
    assert_eq!(issue.author, Some(login("alice")));
    assert_eq!(issue.created_at, NOW);
    assert!(pull.pull_request);
    assert_eq!(pull.state, IssueState::Open);
    let [listing] = github
        .sent("GET", "/repos/acme/widgets/issues?")
        .try_into()
        .unwrap();
    assert!(
        listing.path.contains("since=2026-12-14T09%3A00%3A00Z"),
        "{}",
        listing.path
    );
}

#[tokio::test]
async fn a_read_sent_with_its_version_tag_is_answered_unchanged() {
    let github = GitHub::new();
    let tag = Etag::parse("W/\"abc\"").unwrap();
    github.fake.then_answer(HttpAnswer::new(304, ""));
    let read = github
        .tracker
        .issues(&token(ALICE), &repo(), &all_since(NOW), Some(&tag))
        .await
        .unwrap()
        .value;
    assert!(matches!(read, Conditional::Unchanged), "{read:?}");
    let [asked] = github
        .sent("GET", "/repos/acme/widgets/issues?")
        .try_into()
        .unwrap();
    assert_eq!(asked.header("if-none-match"), Some("W/\"abc\""));
}

#[tokio::test]
async fn a_changed_answer_carries_its_version_tag() {
    let github = GitHub::new();
    github
        .fake
        .then_answer(HttpAnswer::new(200, "[]").with_header("etag", "W/\"def\""));
    let read = github
        .tracker
        .issues(&token(ALICE), &repo(), &all_since(NOW), None)
        .await
        .unwrap()
        .value;
    let Conditional::Changed { value, etag } = read else {
        panic!("{read:?}");
    };
    assert!(value.is_empty());
    assert_eq!(etag, Some(Etag::parse("W/\"def\"").unwrap()));
}

#[tokio::test]
async fn a_rest_answer_reports_the_rest_allowance_and_a_graph_answer_the_graph_one() {
    let github = GitHub::new();
    let rest = github
        .tracker
        .issues(&token(ALICE), &repo(), &all_since(NOW), None)
        .await
        .unwrap()
        .allowance;
    assert_eq!(rest.rest_remaining, Some(4999));
    assert_eq!(rest.graphql_remaining, None);
    assert_eq!(rest.reset_at, Some(datetime!(2026-12-14 11:00:00 UTC)));
    github.fake.then_graphql(
        graph(&json!({ "repository": { "issue": { "timelineItems": { "nodes": [] } } } }))
            .with_header("x-ratelimit-remaining", "4200")
            .with_header("x-ratelimit-reset", "1797328800"),
    );
    let graphql = github
        .tracker
        .status_actor(&token(ALICE), &board(), &at(1))
        .await
        .unwrap()
        .allowance;
    assert_eq!(graphql.graphql_remaining, Some(4200));
    assert_eq!(graphql.rest_remaining, None);
}

#[tokio::test]
async fn the_comments_listing_marks_those_on_pull_requests() {
    let github = GitHub::new();
    let base = github.fake.url();
    github.fake.then_answer(HttpAnswer::new(
        200,
        &json!([
            { "id": 11, "body": "On the issue", "user": { "login": "alice" },
              "created_at": "2026-12-14T09:30:00Z", "updated_at": "2026-12-14T09:30:00Z",
              "html_url": format!("{base}/acme/widgets/issues/4#issuecomment-11"),
              "issue_url": format!("{base}/repos/acme/widgets/issues/4") },
            { "id": 12, "body": "On the pull request", "user": { "login": "bob" },
              "created_at": "2026-12-14T09:40:00Z", "updated_at": "2026-12-14T09:41:00Z",
              "html_url": format!("{base}/acme/widgets/pull/5#issuecomment-12"),
              "issue_url": format!("{base}/repos/acme/widgets/issues/5") },
        ])
        .to_string(),
    ));
    let comments = changed(
        github
            .tracker
            .comments(&token(ALICE), &repo(), NOW - time::Duration::hours(1), None)
            .await
            .unwrap()
            .value,
    );
    let [on_issue, on_pull] = comments.as_slice() else {
        panic!("{comments:?}");
    };
    assert_eq!(on_issue.id, 11);
    assert_eq!(on_issue.number, IssueNumber::new(4).unwrap());
    assert_eq!(on_issue.author, Some(login("alice")));
    assert_eq!(on_issue.body, "On the issue");
    assert!(!on_issue.on_pull_request);
    assert_eq!(on_pull.number, IssueNumber::new(5).unwrap());
    assert!(on_pull.on_pull_request);
    assert_eq!(on_pull.updated_at, datetime!(2026-12-14 09:41:00 UTC));
}

fn sha(text: &str) -> CommitSha {
    CommitSha::parse(text).unwrap()
}

#[tokio::test]
async fn the_deployments_since_a_time_are_read_with_their_statuses() {
    let github = GitHub::new();
    github.fake.then_answer(HttpAnswer::new(
        200,
        &json!([
            { "id": 21, "sha": "aaaa1111", "environment": "staging", "created_at": "2026-12-14T09:50:00Z" },
            { "id": 20, "sha": "bbbb2222", "environment": "production", "created_at": "2026-12-14T08:00:00Z" },
        ])
        .to_string(),
    ));
    let deployments = changed(
        github
            .tracker
            .deployments(&token(ALICE), &repo(), NOW - time::Duration::hours(1), None)
            .await
            .unwrap()
            .value,
    );
    let [deployment] = deployments.as_slice() else {
        panic!("only the deployment since the time: {deployments:?}");
    };
    assert_eq!(deployment.id, 21);
    assert_eq!(deployment.environment, "staging");
    assert_eq!(deployment.sha, sha("aaaa1111"));
    github.fake.then_answer(HttpAnswer::new(
        200,
        &json!([
            { "state": "success", "created_at": "2026-12-14T09:55:00Z" },
            { "state": "in_progress", "created_at": "2026-12-14T09:51:00Z" },
        ])
        .to_string(),
    ));
    let statuses = github
        .tracker
        .deployment_statuses(&token(ALICE), &repo(), 21, None)
        .await
        .unwrap()
        .value;
    let Conditional::Changed {
        value: statuses, ..
    } = statuses
    else {
        panic!("a first read is never unchanged");
    };
    let states: Vec<DeploymentState> = statuses.iter().map(|status| status.state).collect();
    assert_eq!(
        states,
        [DeploymentState::Success, DeploymentState::InProgress]
    );
    assert!(
        github
            .sent("GET", "/repos/acme/widgets/deployments/21/statuses")
            .len()
            == 1
    );
}

#[tokio::test]
async fn a_commit_is_in_another_when_the_other_is_ahead_of_it_or_the_same() {
    for (status, contained) in [
        ("ahead", true),
        ("identical", true),
        ("behind", false),
        ("diverged", false),
    ] {
        let github = GitHub::new();
        github.fake.then_answer(HttpAnswer::new(
            200,
            &json!({ "status": status, "ahead_by": 1, "behind_by": 0 }).to_string(),
        ));
        let answer = github
            .tracker
            .contains(&token(ALICE), &repo(), &sha("aaaa1111"), &sha("bbbb2222"))
            .await
            .unwrap()
            .value;
        assert_eq!(answer, contained, "{status}");
        assert_eq!(
            github
                .sent("GET", "/repos/acme/widgets/compare/aaaa1111...bbbb2222")
                .len(),
            1
        );
    }
}

#[tokio::test]
async fn a_merged_pull_request_answers_its_merge_commit_and_an_unmerged_one_none() {
    let github = GitHub::new();
    github.fake.then_answer(HttpAnswer::new(
        200,
        &json!({ "number": 5, "merged": true, "merge_commit_sha": "cccc3333" }).to_string(),
    ));
    let merged = changed(
        github
            .tracker
            .merge_commit(&token(ALICE), &at(5), None)
            .await
            .unwrap()
            .value,
    );
    assert_eq!(merged, Some(sha("cccc3333")));
    github.fake.then_answer(HttpAnswer::new(
        200,
        &json!({ "number": 6, "merged": false, "merge_commit_sha": "dddd4444" }).to_string(),
    ));
    let open = changed(
        github
            .tracker
            .merge_commit(&token(ALICE), &at(6), None)
            .await
            .unwrap()
            .value,
    );
    assert_eq!(open, None);
    assert_eq!(github.sent("GET", "/repos/acme/widgets/pulls/").len(), 2);
}

#[tokio::test]
async fn a_comment_on_a_pull_request_carries_its_marker_and_is_found_by_it() {
    let github = GitHub::new();
    github.fake.open_pull_request(REPO, "bob", "Fix it");
    let marker = CommentMarker::close(ItemId(4));
    github
        .tracker
        .comment_on_pull_request(&token(ALICE), &at(1), "Merged into the release.", &marker)
        .await
        .unwrap();
    let found = github
        .tracker
        .find_marked_pull_request_comment(&token(ALICE), &at(1), &marker)
        .await;
    assert_eq!(found, Ok(true));
    let [comment] = github.fake.comments(REPO, 1).try_into().unwrap();
    assert_eq!(
        comment.body,
        "Merged into the release.\n\n<!-- yw item 4 close -->"
    );
}
