//! The tracker ingest, through the real router over a real SQLite file and the GitHub adapter
//! pointed at a stand-in for GitHub: each pass is the one the server runs on a schedule, called
//! directly with the clock the test moves. What people do on GitHub reaches yw: a new issue
//! becomes one item, a new comment one note, a closed issue completes its item and a reopened one
//! opens it again, a deployment lifts the holds it meets, and a board column changed by hand is
//! put back, telling whoever moved it. The first pass over a project takes the board as it finds
//! it. Every read is made with the reader's token, within what that token has left.

use axum::http::StatusCode;
use serde_json::{Value, json};
use time::Duration;

use yw_domain::ids::ItemId;
use yw_domain::member::Role;
use yw_domain::tracker::issue_marker;
use yw_fake_endpoints::FakeGitHub;

use crate::support::{Person, World};

const ALICE_TOKEN: &str = "ghp_tpYlSXpfKtHFvUCsMehGAkWvjFAcQeWJKYuv";
const BOB_TOKEN: &str = "ghp_SwMFLZDefrESQedUStPKRCsTyQwbDwkNhFdn";
const REPO: &str = "acme/widgets";
const COLUMNS: &[&str] = &["Todo", "In progress", "Code review", "Ready for QA", "Done"];
const C1: &str = "1111111111111111111111111111111111111111";
const C2: &str = "2222222222222222222222222222222222222222";
const C3: &str = "3333333333333333333333333333333333333333";

/// The tracker table of a project of one repository, `acme/widgets`, whose board is acme's
/// board 1 with its columns mapped, read by alice, publishing an item when it is claimed.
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

/// GitHub's stand-in with acme's board and the tokens of alice and bob, its clock set to the
/// project's; a project whose server reaches it, with alice its admin and the tracker's reader,
/// erin another admin and bob a member, alice and bob with their tokens stored.
struct Hub {
    github: FakeGitHub,
    world: World,
    alice: Person,
    bob: Person,
    erin: Person,
    bob_session: u64,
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
        let erin = world.member(&alice, "erin", Role::Admin).await;
        let hub = Self {
            bob_session: world.session(&bob, "laptop").await,
            github,
            world,
            alice,
            bob,
            erin,
            minutes: 0,
        };
        hub.store_token(&hub.alice, ALICE_TOKEN).await;
        hub.store_token(&hub.bob, BOB_TOKEN).await;
        let applied = hub
            .world
            .put(&hub.alice, "/v1/admin/settings", settings())
            .await;
        assert_eq!(applied.status, StatusCode::OK, "{}", applied.body);
        hub
    }

    async fn store_token(&self, who: &Person, token: &str) {
        let stored = self.world.put_text(who, "/v1/tracker/token", token).await;
        assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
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

    /// One pass of the ingest, as the server runs it.
    async fn ingest(&self) {
        let report = self.world.app.tracker_ingest.execute().await.unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    /// One pass of the worker, as the server runs it.
    async fn pass(&self) {
        let report = self.world.app.tracker_worker.execute().await.unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    async fn ok(&self, who: &Person, path: &str, body: Value) -> Value {
        let answer = self.world.post(who, path, body).await;
        assert!(answer.status.is_success(), "{path}: {}", answer.body);
        answer.body
    }

    async fn create(&self, title: &str, fields: Value) -> u64 {
        let mut body = fields;
        body["title"] = Value::from(title);
        let created = self.world.post(&self.alice, "/v1/items", body).await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        created.body["item"]["id"].as_u64().unwrap()
    }

    /// Creates an item as alice and opens its issue at once; a pass writes its first row.
    async fn published(&self, title: &str) -> u64 {
        let item = self.create(title, json!({})).await;
        self.ok(&self.alice, &format!("/v1/items/{item}/publish"), json!({}))
            .await;
        self.pass().await;
        item
    }

    async fn claim(&self, item: u64) -> StatusCode {
        self.world
            .post(
                &self.bob,
                &format!("/v1/items/{item}/claim"),
                json!({"session_id": self.bob_session}),
            )
            .await
            .status
    }

    /// The items whose reference names issue `number`.
    async fn items_of(&self, number: u64) -> Vec<Value> {
        let listed = self.world.get(&self.alice, "/v1/items").await;
        let reference = format!("gh:{REPO}#{number}");
        listed.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["ref"] == reference.as_str())
            .cloned()
            .collect()
    }

    /// The one item whose reference names issue `number`.
    async fn item_of(&self, number: u64) -> Value {
        let mut items = self.items_of(number).await;
        assert_eq!(items.len(), 1, "{items:?}");
        items.remove(0)
    }

    /// `GET /v1/items/{id}`.
    async fn shown(&self, item: u64) -> Value {
        let shown = self
            .world
            .get(&self.alice, &format!("/v1/items/{item}"))
            .await;
        assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
        shown.body
    }

    /// The column of the issue's row on acme's board, and how many values were written on it.
    fn row(&self, number: u64) -> (Option<String>, Vec<String>) {
        self.github
            .board_rows()
            .into_iter()
            .find(|row| row.repo == REPO && row.number == number)
            .map(|row| {
                (
                    row.values
                        .iter()
                        .find(|(field, _)| field == "Status")
                        .map(|(_, value)| value.clone()),
                    row.writes.iter().map(|write| write.login.clone()).collect(),
                )
            })
            .unwrap_or_default()
    }

    async fn status(&self) -> Value {
        let answer = self.world.get(&self.alice, "/v1/tracker/status").await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body["tracker"].clone()
    }

    /// How many conversations `who` was sent whose subject holds `words`.
    async fn told(&self, who: &Person, words: &str) -> Vec<Value> {
        let answer = self.world.get(who, "/v1/threads").await;
        answer.body["threads"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|summary| {
                summary["thread"]["subject"]
                    .as_str()
                    .is_some_and(|subject| subject.contains(words))
            })
            .cloned()
            .collect()
    }

    /// The requests GitHub received so far.
    fn requests(&self) -> usize {
        self.github.requests().len()
    }
}

#[tokio::test]
async fn a_new_issue_becomes_one_item_however_often_the_ingest_runs_and_a_new_comment_one_note_by_its_author()
 {
    let mut hub = Hub::new().await;
    hub.ingest().await;
    hub.later(5);
    let number = hub.github.open_issue(
        REPO,
        "dave-gh",
        "Totals are wrong",
        "The invoice total is off by a cent.",
    );

    hub.later(5);
    hub.ingest().await;
    hub.later(5);
    hub.ingest().await;

    let item = hub.item_of(number).await;
    assert_eq!(item["title"], "Totals are wrong");
    assert_eq!(item["source"], "tracker");
    let id = item["id"].as_u64().unwrap();
    assert_eq!(
        hub.shown(id).await["context"]["summary"],
        "The invoice total is off by a cent."
    );
    assert!(
        hub.github.issues(REPO).len() == 1,
        "the item's issue is the one read, not a second"
    );

    hub.later(5);
    hub.github
        .comment_as(REPO, number, "bob-gh", "Seen on staging too.");
    hub.github
        .comment_as(REPO, number, "dave-gh", &"x".repeat(3000));
    hub.later(5);
    hub.ingest().await;
    hub.later(5);
    hub.ingest().await;

    let notes = hub.shown(id).await["context"]["notes"].clone();
    let notes = notes.as_array().unwrap();
    assert_eq!(notes.len(), 2, "{notes:?}");
    let by_bob = notes
        .iter()
        .find(|note| note["text"] == "Seen on staging too.")
        .unwrap();
    assert_eq!(by_bob["author"], "bob");
    let stranger = notes
        .iter()
        .find(|note| note["text"].as_str().unwrap().starts_with("xxx"))
        .unwrap();
    assert_eq!(stranger["tracker_author"], "dave-gh");
    let text = stranger["text"].as_str().unwrap();
    assert!(text.chars().count() <= 2000);
    assert!(text.ends_with("The full text is on the issue."), "{text}");
}

#[tokio::test]
async fn a_column_moved_by_hand_is_put_back_and_whoever_moved_it_is_told_the_board_follows_yw() {
    let mut hub = Hub::new().await;
    hub.published("Refund rounding").await;
    assert_eq!(hub.row(1).0.as_deref(), Some("Todo"));
    hub.ingest().await;
    hub.later(5);
    hub.github
        .move_row("acme", 1, REPO, 1, "In progress", "bob-gh");

    hub.ingest().await;
    hub.pass().await;

    let (column, writers) = hub.row(1);
    assert_eq!(column.as_deref(), Some("Todo"));
    assert_eq!(writers.last().map(String::as_str), Some("alice-gh"));
    let told = hub.told(&hub.bob, "board follows yw").await;
    assert_eq!(told.len(), 1, "{told:?}");
    hub.later(5);
    hub.ingest().await;
    assert_eq!(hub.told(&hub.bob, "board follows yw").await.len(), 1);
}

#[tokio::test]
async fn three_rows_one_person_moved_by_hand_send_that_person_one_message_naming_them_all() {
    let mut hub = Hub::new().await;
    for title in ["Refund rounding", "Totals", "Tax lines"] {
        hub.published(title).await;
    }
    hub.ingest().await;
    hub.later(5);
    for number in 1..=3 {
        hub.github
            .move_row("acme", 1, REPO, number, "Code review", "bob-gh");
    }

    hub.ingest().await;

    let told = hub.told(&hub.bob, "board follows yw").await;
    assert_eq!(told.len(), 1, "{told:?}");
    let thread = told[0]["thread"]["id"].as_u64().unwrap();
    let read = hub
        .world
        .get(&hub.bob, &format!("/v1/threads/{thread}"))
        .await;
    let body = read.body["messages"][0]["body"]
        .as_str()
        .unwrap()
        .to_owned();
    for number in 1..=3 {
        assert!(body.contains(&format!("{REPO}#{number}")), "{body}");
    }
}

#[tokio::test]
async fn a_closed_issues_row_in_done_is_not_written_back_and_its_claimed_item_is_completed() {
    let mut hub = Hub::new().await;
    let item = hub.published("Refund rounding").await;
    assert_eq!(hub.claim(item).await, StatusCode::OK);
    hub.pass().await;
    hub.ingest().await;
    let written = hub.row(1).1.len();
    hub.later(5);
    hub.github.close_issue(REPO, 1);
    hub.github.move_row("acme", 1, REPO, 1, "Done", "acme-bot");

    hub.ingest().await;
    hub.pass().await;

    let shown = hub.shown(item).await;
    assert_eq!(shown["item"]["status"], "done");
    assert_eq!(shown["item"]["closed"], true);
    let (column, writes) = hub.row(1);
    assert_eq!(column.as_deref(), Some("Done"));
    assert_eq!(writes.len(), written, "nothing written on the row");
}

#[tokio::test]
async fn the_first_pass_over_a_board_takes_its_rows_as_they_stand_and_writes_none_back() {
    let hub = Hub::new().await;
    let first = hub
        .github
        .open_issue(REPO, "carol-gh", "Refund rounding", "");
    let second = hub.github.open_issue(REPO, "carol-gh", "Totals", "");
    hub.github
        .move_row("acme", 1, REPO, first, "In progress", "carol-gh");
    hub.github
        .move_row("acme", 1, REPO, second, "Code review", "carol-gh");

    hub.ingest().await;
    hub.pass().await;

    assert_eq!(hub.items_of(first).await.len(), 1);
    assert_eq!(hub.items_of(second).await.len(), 1);
    assert_eq!(hub.row(first), (Some("In progress".to_owned()), Vec::new()));
    assert_eq!(
        hub.row(second),
        (Some("Code review".to_owned()), Vec::new())
    );
}

#[tokio::test]
async fn an_adopted_ready_for_qa_row_moves_its_claimed_item_to_ready_for_qa() {
    let hub = Hub::new().await;
    let number = hub
        .github
        .open_issue(REPO, "carol-gh", "Refund rounding", "");
    hub.github
        .move_row("acme", 1, REPO, number, "Ready for QA", "carol-gh");
    let item = hub
        .create(
            "Refund rounding",
            json!({"ref": format!("gh:{REPO}#{number}")}),
        )
        .await;
    assert_eq!(hub.claim(item).await, StatusCode::OK);

    hub.ingest().await;

    assert_eq!(hub.shown(item).await["context"]["stage"], "ready_for_qa");
}

#[tokio::test]
async fn the_first_pass_makes_items_of_open_issues_completes_recently_closed_ones_and_no_note_of_old_comments()
 {
    let hub = Hub::new().await;
    hub.github.set_now("2026-01-01T09:00:00Z");
    let open = hub.github.open_issue(REPO, "carol-gh", "Old but open", "");
    hub.github
        .comment_as(REPO, open, "carol-gh", "An old comment.");
    let pull = hub.github.open_pull_request(REPO, "carol-gh", "Fix totals");
    let long_closed = hub.github.open_issue(REPO, "carol-gh", "Long closed", "");
    let recently_closed = hub
        .github
        .open_issue(REPO, "carol-gh", "Recently closed", "");
    hub.github.set_now("2026-01-20T09:00:00Z");
    hub.github.close_issue(REPO, long_closed);
    hub.github.set_now("2026-02-20T09:00:00Z");
    hub.github.close_issue(REPO, recently_closed);
    hub.github.set_now("2026-03-02T09:00:00Z");
    let long = hub
        .create(
            "Long closed",
            json!({"ref": format!("gh:{REPO}#{long_closed}")}),
        )
        .await;
    let recent = hub
        .create(
            "Recently closed",
            json!({"ref": format!("gh:{REPO}#{recently_closed}")}),
        )
        .await;
    assert_eq!(hub.claim(recent).await, StatusCode::OK);

    hub.ingest().await;

    let made = hub.item_of(open).await;
    assert!(
        hub.items_of(pull).await.is_empty(),
        "a pull request is no item"
    );
    let notes = &hub.shown(made["id"].as_u64().unwrap()).await["context"]["notes"];
    assert_eq!(notes, &json!([]));
    assert_eq!(hub.shown(recent).await["item"]["status"], "done");
    assert_eq!(hub.shown(long).await["item"]["status"], "open");
}

#[tokio::test]
async fn an_issue_carrying_an_items_marker_becomes_that_items_issue_and_no_second_item() {
    let mut hub = Hub::new().await;
    let item = hub
        .create("Refund rounding", json!({"severity": "S4"}))
        .await;
    hub.ingest().await;
    hub.later(5);
    let number = hub.github.open_issue(
        REPO,
        "alice-gh",
        "Refund rounding",
        &format!("Opened by hand.\n\n{}", issue_marker(ItemId(item))),
    );

    hub.later(5);
    hub.ingest().await;

    assert_eq!(
        hub.shown(item).await["item"]["ref"],
        format!("gh:{REPO}#{number}")
    );
    assert_eq!(hub.items_of(number).await.len(), 1);
}

#[tokio::test]
async fn a_reopened_issue_lets_its_completed_item_be_claimed_again() {
    let mut hub = Hub::new().await;
    let number = hub
        .github
        .open_issue(REPO, "carol-gh", "Refund rounding", "");
    hub.ingest().await;
    let item = hub.item_of(number).await["id"].as_u64().unwrap();
    assert_eq!(hub.claim(item).await, StatusCode::OK);
    hub.later(5);
    hub.github.close_issue(REPO, number);
    hub.later(5);
    hub.ingest().await;
    assert_eq!(hub.shown(item).await["item"]["status"], "done");
    assert_ne!(hub.claim(item).await, StatusCode::OK, "done while closed");

    hub.later(5);
    hub.github.reopen_issue(REPO, number);
    hub.later(5);
    hub.ingest().await;

    assert_eq!(hub.claim(item).await, StatusCode::OK);
}

#[tokio::test]
async fn a_deployment_whose_commit_contains_the_held_commit_lifts_the_hold_in_that_environment_only()
 {
    let mut hub = Hub::new().await;
    let item = hub.create("Refund rounding", json!({})).await;
    let held = hub
        .world
        .post(
            &hub.bob,
            &format!("/v1/items/{item}/holds"),
            json!({"until": {"kind": "until_commit", "repo": "widgets", "commit": C1,
                             "environment": "production"},
                   "text": "waits for the fix to ship"}),
        )
        .await;
    assert_eq!(held.status, StatusCode::CREATED, "{}", held.body);
    hub.github.commits(REPO, &[C1, C2, C3]);
    hub.ingest().await;
    hub.later(5);
    hub.github.deploy(REPO, "staging", C3, "success");
    hub.later(5);
    hub.ingest().await;
    assert_eq!(
        hub.shown(item).await["context"]["holds"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "a deployment elsewhere lifts nothing"
    );

    hub.later(5);
    hub.github.deploy(REPO, "production", C2, "success");
    hub.later(5);
    hub.ingest().await;

    assert_eq!(hub.shown(item).await["context"]["holds"], json!([]));
}

#[tokio::test]
async fn an_items_merged_work_deployed_to_production_lifts_the_hold_waiting_for_it_and_shows_on_the_item()
 {
    let mut hub = Hub::new().await;
    let worker = hub.world.member(&hub.alice, "worker", Role::Importer).await;
    let first = hub.create("Totals in the footer", json!({})).await;
    let second = hub.create("Totals in the export", json!({})).await;
    assert_eq!(hub.claim(first).await, StatusCode::OK);
    let pull = hub.github.open_pull_request(REPO, "bob-gh", "Fix totals");
    let pr = format!("{REPO}#{pull}");
    hub.ok(
        &hub.bob,
        &format!("/v1/items/{first}/review"),
        json!({"pr": pr, "more": false}),
    )
    .await;
    let held = hub
        .world
        .post(
            &hub.alice,
            &format!("/v1/items/{second}/holds"),
            json!({"until": {"kind": "until_item", "item": first,
                             "reaches": "deployed:production"},
                   "text": "the export reads the footer's totals"}),
        )
        .await;
    assert_eq!(held.status, StatusCode::CREATED, "{}", held.body);
    hub.github.commits(REPO, &[C1, C2, C3]);
    hub.github.merge_pull_request(REPO, pull, C2);
    hub.ok(
        &worker,
        "/v1/prs/merged",
        json!({"pr": pr, "base": "main", "merged_at": "2026-03-02T09:00:00Z"}),
    )
    .await;
    hub.ingest().await;
    hub.later(5);
    hub.github.deploy(REPO, "staging", C3, "success");
    hub.later(5);
    hub.ingest().await;
    assert_eq!(
        hub.shown(second).await["context"]["holds"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "work deployed elsewhere lifts nothing"
    );

    hub.later(5);
    hub.github.deploy(REPO, "production", C3, "success");
    hub.later(5);
    hub.ingest().await;

    assert_eq!(hub.shown(second).await["context"]["holds"], json!([]));
    let pulls = &hub.shown(first).await["context"]["pull_requests"];
    assert_eq!(pulls[0]["merge_commit"], C2, "{pulls}");
    assert_eq!(
        pulls[0]["deployed_to"],
        json!(["production", "staging"]),
        "{pulls}"
    );
}

#[tokio::test]
async fn a_pass_asks_again_for_what_it_read_before_with_the_tag_github_gave_it() {
    let mut hub = Hub::new().await;
    let number = hub
        .github
        .open_issue(REPO, "carol-gh", "Refund rounding", "");
    hub.later(5);
    hub.github
        .comment_as(REPO, number, "carol-gh", "Seen on the export too.");
    hub.later(5);
    hub.ingest().await;
    hub.later(5);
    hub.github.deploy(REPO, "staging", C1, "in_progress");
    hub.later(5);
    hub.ingest().await;
    hub.later(5);
    let before = hub.requests();

    hub.ingest().await;

    let reads: Vec<_> = hub.github.requests()[before..]
        .iter()
        .filter(|request| request.method == "GET" && request.path.starts_with("/repos/"))
        .cloned()
        .collect();
    for listing in [
        "/issues?",
        "/issues/comments?",
        "/deployments?",
        "/statuses",
    ] {
        assert!(
            reads.iter().any(|request| request.path.contains(listing)),
            "{listing} is read: {reads:?}"
        );
    }
    let untagged: Vec<&str> = reads
        .iter()
        .filter(|request| request.header("if-none-match").is_none())
        .map(|request| request.path.as_str())
        .collect();
    assert!(untagged.is_empty(), "read without their tag: {untagged:?}");
}

#[tokio::test]
async fn a_pass_stops_reading_once_the_readers_allowance_is_low_and_the_next_picks_up_there() {
    let mut hub = Hub::new().await;
    hub.github.allowance_left(900);
    let before = hub.requests();

    hub.ingest().await;

    let read: Vec<String> = hub.github.requests()[before..]
        .iter()
        .map(|request| request.path.clone())
        .collect();
    assert!(!read.is_empty());
    assert!(
        read.iter()
            .all(|path| path.starts_with("/repos/acme/widgets/issues?")),
        "only the first step's listings are read: {read:?}"
    );
    let stopped = &hub.status().await["passes"]["ingest"]["stopped"];
    assert_eq!(stopped["reason"], "reader_allowance", "{stopped}");
    assert_eq!(stopped["resumes_at"], "comments acme/widgets");

    hub.github.allowance_left(4999);
    hub.later(60);
    let before = hub.requests();
    hub.ingest().await;

    let first = &hub.github.requests()[before];
    assert!(
        first
            .path
            .starts_with("/repos/acme/widgets/issues/comments?"),
        "{}",
        first.path
    );
    assert_eq!(
        hub.status().await["passes"]["ingest"]["stopped"],
        Value::Null
    );
}

#[tokio::test]
async fn a_reader_without_a_token_stops_the_pass_before_any_call_and_its_people_hear_once_an_outage()
 {
    let mut hub = Hub::new().await;
    let cleared = hub.world.delete(&hub.alice, "/v1/tracker/token").await;
    assert!(cleared.status.is_success(), "{}", cleared.body);
    let before = hub.requests();

    hub.ingest().await;
    hub.later(5);
    hub.ingest().await;

    assert_eq!(hub.requests(), before, "nothing is asked of GitHub");
    let stopped = &hub.status().await["passes"]["ingest"]["stopped"];
    assert_eq!(stopped["reason"], "no_reader_token", "{stopped}");
    assert_eq!(hub.told(&hub.alice, "reader").await.len(), 1);
    assert_eq!(hub.told(&hub.erin, "reader").await.len(), 1);
    assert!(hub.told(&hub.bob, "reader").await.is_empty());

    hub.store_token(&hub.alice, ALICE_TOKEN).await;
    hub.later(5);
    hub.ingest().await;
    assert_eq!(
        hub.status().await["passes"]["ingest"]["stopped"],
        Value::Null
    );
    let cleared = hub.world.delete(&hub.alice, "/v1/tracker/token").await;
    assert!(cleared.status.is_success(), "{}", cleared.body);
    hub.later(5);
    hub.ingest().await;

    assert_eq!(hub.told(&hub.alice, "reader").await.len(), 2);
}
