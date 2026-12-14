//! The forge inside the server, through the real router over a real SQLite file and the GitHub
//! adapter pointed at a stand-in for GitHub: each pass is the one the server runs on a schedule,
//! called directly with the clock the test moves. A pull request a claim in review waits for that
//! is merged on GitHub completes the claim once, however many passes see it, and one closed
//! unmerged sends the claim back to work; whether it merges cleanly reaches yw when it changes. A
//! member's comment on a pull request is posted once, even when the answer to its first post was
//! lost. While the tracker owns the forge, an outside forge's reports are refused.

use axum::http::StatusCode;
use serde_json::{Value, json};
use time::Duration;

use yw_domain::member::Role;
use yw_fake_endpoints::FakeGitHub;

use crate::support::{Person, World, assert_error};

const ALICE_TOKEN: &str = "ghp_tpYlSXpfKtHFvUCsMehGAkWvjFAcQeWJKYuv";
const BOB_TOKEN: &str = "ghp_SwMFLZDefrESQedUStPKRCsTyQwbDwkNhFdn";
const REPO: &str = "acme/widgets";
const COLUMNS: &[&str] = &["Todo", "In progress", "Code review", "Ready for QA", "Done"];
const C1: &str = "1111111111111111111111111111111111111111";

/// The tracker table of a project of one repository, `acme/widgets`, read by alice.
fn settings() -> Value {
    json!({
        "stale_after": "1h",
        "release_after": "1d",
        "repos": [{"id": "widgets", "remote": "https://github.com/acme/widgets.git"}],
        "tracker": {
            "kind": "github",
            "board": {"owner": "acme", "number": 1, "owner_type": "organization"},
            "repos": [REPO],
            "default_repo": REPO,
            "reader": "alice",
            "publish": {"when": "claimed_or_severity", "min_severity": "S1"},
            "columns": {"published": "Todo", "claimed": "In progress",
                        "in_review": "Code review", "ready_for_qa": "Ready for QA"},
        },
    })
}

/// GitHub's stand-in with acme's board and the tokens of alice and bob; a project whose server
/// reaches it, with alice its admin and the tracker's reader and bob a member, both with their
/// tokens stored; and an item of bob's, published as issue 1 and claimed by him.
struct Hub {
    github: FakeGitHub,
    world: World,
    alice: Person,
    bob: Person,
    item: u64,
    minutes: i64,
}

impl Hub {
    async fn new() -> Self {
        let github = FakeGitHub::start().unwrap();
        github.board("acme", 1, &[("Status", COLUMNS)]);
        github.user(ALICE_TOKEN, "alice-gh", Some("repo, project"));
        github.user(BOB_TOKEN, "bob-gh", Some("repo, project"));
        github.set_now("2026-03-02T09:00:00Z");
        let world = World::on_github(&github).await;
        let alice = world.project("widgets", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let session = world.session(&bob, "laptop").await;
        for (who, token) in [(&alice, ALICE_TOKEN), (&bob, BOB_TOKEN)] {
            let stored = world.put_text(who, "/v1/tracker/token", token).await;
            assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
        }
        let applied = world.put(&alice, "/v1/admin/settings", settings()).await;
        assert_eq!(applied.status, StatusCode::OK, "{}", applied.body);
        let created = world
            .post(&alice, "/v1/items", json!({"title": "Refund rounding"}))
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        let item = created.body["item"]["id"].as_u64().unwrap();
        let claimed = world
            .post(
                &bob,
                &format!("/v1/items/{item}/claim"),
                json!({"session_id": session}),
            )
            .await;
        assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
        let hub = Self {
            github,
            world,
            alice,
            bob,
            item,
            minutes: 0,
        };
        hub.pass().await;
        hub
    }

    /// Moves the project's clock and GitHub's on by `minutes`, within the first day.
    fn later(&mut self, minutes: i64) {
        self.minutes += minutes;
        self.world.fakes.clock.advance(Duration::minutes(minutes));
        let hours = 9 + self.minutes / 60;
        let rest = self.minutes % 60;
        self.github
            .set_now(&format!("2026-03-02T{hours:02}:{rest:02}:00Z"));
    }

    /// One pass of the forge, as the server runs it.
    async fn forge(&self) {
        let report = self.world.app.tracker_forge.execute().await.unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    /// One pass of the worker, as the server runs it.
    async fn pass(&self) {
        let report = self.world.app.tracker_worker.execute().await.unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    /// Bob opens a pull request from his own branch into `main`, and his claim records it.
    async fn in_review(&self) -> u64 {
        let number = self
            .github
            .open_pull_request(REPO, "bob-gh", "Round refunds");
        let reviewed = self
            .world
            .post(
                &self.bob,
                &format!("/v1/items/{}/review", self.item),
                json!({"pr": format!("{REPO}#{number}")}),
            )
            .await;
        assert_eq!(reviewed.status, StatusCode::OK, "{}", reviewed.body);
        number
    }

    async fn shown(&self) -> Value {
        let shown = self
            .world
            .get(&self.alice, &format!("/v1/items/{}", self.item))
            .await;
        assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
        shown.body
    }

    /// The kinds of the project's events, oldest first.
    async fn kinds(&self) -> Vec<String> {
        let events = self.world.get(&self.alice, "/v1/events").await;
        events.body["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["kind"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn count(&self, kind: &str) -> usize {
        self.kinds()
            .await
            .iter()
            .filter(|known| *known == kind)
            .count()
    }

    async fn status(&self) -> Value {
        let answer = self.world.get(&self.alice, "/v1/tracker/status").await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body["tracker"].clone()
    }

    async fn comment(&self, number: u64, key: &str) -> crate::support::Answer {
        self.world
            .post(
                &self.alice,
                "/v1/tracker/comments",
                json!({"repo": REPO, "number": number, "key": key,
                       "body": "Shipped in release 7."}),
            )
            .await
    }
}

#[tokio::test]
async fn a_merge_the_forge_sees_completes_the_claim_waiting_for_it_once_however_many_passes_see_it()
{
    let mut hub = Hub::new().await;
    let number = hub.in_review().await;
    hub.forge().await;
    hub.later(5);
    hub.github.merge_pull_request(REPO, number, C1);

    hub.later(1);
    hub.forge().await;
    let after_first = hub.kinds().await;
    hub.later(2);
    hub.forge().await;

    let shown = hub.shown().await;
    assert_eq!(shown["item"]["status"], "done");
    assert_eq!(hub.count("completed_by_merge").await, 1);
    assert_eq!(hub.count("pr_merged").await, 1);
    assert_eq!(
        hub.kinds().await,
        after_first,
        "a pass over the same answers records nothing"
    );
    let status = hub.status().await;
    let forge = &status["passes"]["forge"];
    assert!(forge["last_ended_at"].is_string(), "{status}");
    assert!(forge["cursors"][REPO].is_string(), "{status}");
}

#[tokio::test]
async fn a_close_the_forge_sees_sends_the_claim_back_to_work() {
    let mut hub = Hub::new().await;
    let number = hub.in_review().await;
    hub.forge().await;
    hub.later(5);
    hub.github.close_issue(REPO, number);

    hub.later(1);
    hub.forge().await;

    let shown = hub.shown().await;
    assert_eq!(shown["item"]["status"], "claimed");
    assert_eq!(shown["claim"]["state"], "working", "{shown}");
    assert_eq!(hub.count("pr_closed").await, 1);
    assert_eq!(hub.count("review_ended").await, 1);
}

#[tokio::test]
async fn a_merge_made_while_no_forge_ran_completes_the_claim_at_the_first_pass() {
    let mut hub = Hub::new().await;
    let number = hub.in_review().await;
    hub.github.merge_pull_request(REPO, number, C1);
    hub.later(60);

    hub.forge().await;

    assert_eq!(hub.shown().await["item"]["status"], "done");
    assert_eq!(hub.count("completed_by_merge").await, 1);
}

#[tokio::test]
async fn mergeability_is_recorded_when_it_changes_and_an_answer_github_still_works_out_records_nothing()
 {
    let mut hub = Hub::new().await;
    let number = hub.in_review().await;
    hub.forge().await;
    assert_eq!(hub.count("pr_state_reported").await, 0);

    hub.github.set_mergeable(REPO, number, None);
    hub.later(2);
    hub.forge().await;
    assert_eq!(
        hub.count("pr_state_reported").await,
        0,
        "unknown is not a change"
    );

    hub.github.set_mergeable(REPO, number, Some(false));
    hub.later(2);
    hub.forge().await;
    hub.later(2);
    hub.forge().await;
    assert_eq!(hub.count("pr_state_reported").await, 1);
}

#[tokio::test]
async fn a_comment_filed_twice_whose_first_post_lost_its_answer_shows_once_on_the_pull_request() {
    let mut hub = Hub::new().await;
    let number = hub.github.open_pull_request(REPO, "carol-gh", "Release 7");

    let first = hub.comment(number, "release-7").await;
    let second = hub.comment(number, "release-7").await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    assert_eq!(second.status, StatusCode::OK, "{}", second.body);
    assert_eq!(first.body["action"]["id"], second.body["action"]["id"]);
    hub.github.lose_next_write_answer();
    hub.pass().await;
    hub.later(30);
    hub.pass().await;

    let comments = hub.github.comments(REPO, number);
    assert_eq!(comments.len(), 1, "{comments:?}");
    assert!(comments[0].body.starts_with("Shipped in release 7."));
    assert!(comments[0].body.contains("<!-- yw comment release-7 -->"));
    assert_eq!(comments[0].author, "alice-gh");
}

#[tokio::test]
async fn a_comment_reaches_only_a_repository_the_tracker_lists() {
    let hub = Hub::new().await;
    let unlisted = hub
        .world
        .post(
            &hub.alice,
            "/v1/tracker/comments",
            json!({"repo": "acme/gadgets", "number": 3, "key": "release-7", "body": "Shipped."}),
        )
        .await;
    assert_error(&unlisted, StatusCode::UNPROCESSABLE_ENTITY, "unknown_repo");
    let other = hub.world.project("gadgets", "carol").await;
    let off = hub
        .world
        .post(
            &other,
            "/v1/tracker/comments",
            json!({"repo": REPO, "number": 3, "key": "release-7", "body": "Shipped."}),
        )
        .await;
    assert_error(&off, StatusCode::CONFLICT, "tracker_off");
    assert_eq!(hub.status().await["actions"]["queued"], 0);
}

#[tokio::test]
async fn an_outside_forges_reports_are_refused_while_the_tracker_owns_the_forge() {
    let hub = Hub::new().await;
    let number = hub.in_review().await;
    let forge = hub.world.member(&hub.alice, "forge", Role::Importer).await;
    let pr = format!("{REPO}#{number}");
    let item = hub.item;
    let reports = [
        (
            "POST",
            "/v1/prs/merged".to_owned(),
            json!({"pr": pr, "base": "main", "merged_at": "2026-03-02T10:00:00Z"}),
        ),
        ("POST", "/v1/prs/closed".to_owned(), json!({"pr": pr})),
        (
            "POST",
            "/v1/prs/state".to_owned(),
            json!({"pr": pr, "mergeable": false}),
        ),
        (
            "GET",
            "/v1/pr-status?repo=widgets&base=main".to_owned(),
            Value::Null,
        ),
        (
            "PUT",
            format!("/v1/items/{item}/footprint"),
            json!({"repo": "widgets", "branch": "bob/1-refunds", "base": "main",
                   "base_sha": C1, "base_at": "2026-03-02T09:00:00Z",
                   "paths": ["src/refunds.rs"]}),
        ),
        (
            "POST",
            "/v1/slots/deploy/run-finished".to_owned(),
            json!({"workflow": "deploy.yml", "sha": C1, "conclusion": "success"}),
        ),
    ];
    let before = hub.kinds().await;

    for (method, path, body) in reports {
        let answer = match method {
            "POST" => hub.world.post(&forge, &path, body).await,
            "PUT" => hub.world.put(&forge, &path, body).await,
            _ => hub.world.get(&forge, &path).await,
        };
        assert_error(&answer, StatusCode::CONFLICT, "tracker_owns_forge");
        assert!(
            answer.body["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("GitHub")),
            "{path}: {}",
            answer.body
        );
    }

    assert_eq!(hub.kinds().await, before, "nothing changed");
    assert_eq!(hub.shown().await["claim"]["state"], "in_review");
    let claims = hub.world.get(&forge, "/v1/review-claims").await;
    assert_eq!(claims.status, StatusCode::OK, "{}", claims.body);
}

#[tokio::test]
async fn the_forge_stops_once_the_readers_allowance_is_low_and_its_status_says_where() {
    let hub = Hub::new().await;
    hub.in_review().await;
    hub.github.allowance_left(900);
    let before = hub.github.requests().len();

    hub.forge().await;

    let read: Vec<String> = hub.github.requests()[before..]
        .iter()
        .map(|request| request.path.clone())
        .collect();
    assert!(
        !read.is_empty()
            && read
                .iter()
                .all(|path| path.starts_with("/repos/acme/widgets/pulls?")),
        "only the first step's listing is read: {read:?}"
    );
    let status = hub.status().await;
    let stopped = &status["passes"]["forge"]["stopped"];
    assert_eq!(stopped["reason"], "reader_allowance", "{status}");
    assert_eq!(stopped["resumes_at"], format!("reviews {REPO}"));
}

#[tokio::test]
async fn a_read_github_did_not_answer_is_named_in_the_status() {
    let hub = Hub::new().await;
    hub.github.then_answer(yw_fake_endpoints::HttpAnswer::new(
        502,
        r#"{"message":"Bad gateway"}"#,
    ));

    hub.forge().await;

    let status = hub.status().await;
    let unread = status["passes"]["forge"]["unread"].as_array().unwrap();
    assert_eq!(unread.len(), 1, "{status}");
    assert!(unread[0].as_str().unwrap().contains(REPO), "{status}");
}
