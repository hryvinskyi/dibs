//! What the tests share: a stand-in for GitHub with alice's and bob's tokens, the adapter pointed
//! at it under a clock standing at the stand-in's time, and the names of the examples.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use time::OffsetDateTime;
use time::macros::datetime;

use yw_app::fakes::FixedClock;
use yw_app::ports::IssueAt;
use yw_app::tracker_token::TrackerToken;
use yw_domain::member::ExternalLogin;
use yw_domain::settings::{Board, BoardOwnerType};
use yw_domain::tracker::{IssueNumber, TrackerRepo};
use yw_fake_endpoints::{FakeGitHub, HttpAnswer, HttpRequest};
use yw_tracker_github::{GitHubSettings, GitHubTracker};

/// Alice's token, made up.
pub const ALICE: &str = "ghp_aliceMadeUpToken0000000000000000000a";
/// Bob's token, made up.
pub const BOB: &str = "ghp_bobMadeUpToken000000000000000000000b";
/// The repository of the examples.
pub const REPO: &str = "acme/widgets";
/// The time the stand-in makes records at, as the clock shows it.
pub const NOW: OffsetDateTime = datetime!(2026-12-14 10:00:00 UTC);

/// The stand-in, the adapter and the clock it reads.
pub struct GitHub {
    pub fake: FakeGitHub,
    pub tracker: GitHubTracker,
    pub clock: Arc<FixedClock>,
}

impl GitHub {
    /// A stand-in that takes alice's token (classic, `repo, project`) and bob's, and an adapter
    /// whose whole call may take a second.
    pub fn new() -> Self {
        Self::with_total(Duration::from_secs(1))
    }

    /// The same, with an adapter whose whole call may take `total`.
    pub fn with_total(total: Duration) -> Self {
        let fake = FakeGitHub::start().unwrap();
        fake.user(ALICE, "alice", Some("repo, project"));
        fake.user(BOB, "bob", Some("repo, project"));
        let clock = Arc::new(FixedClock::new(NOW));
        let tracker = tracker_at(&fake.url(), total, &clock);
        Self {
            fake,
            tracker,
            clock,
        }
    }

    /// The requests the stand-in received with this method whose path starts with `path`.
    pub fn sent(&self, method: &str, path: &str) -> Vec<HttpRequest> {
        self.fake
            .requests()
            .into_iter()
            .filter(|request| request.method == method && request.path.starts_with(path))
            .collect()
    }

    /// The bodies of the requests sent to the graph interface, as JSON.
    pub fn graph_requests(&self) -> Vec<Value> {
        self.sent("POST", "/graphql")
            .iter()
            .map(|request| serde_json::from_slice(&request.body).unwrap())
            .collect()
    }
}

/// An adapter pointed at `api`, whose whole call may take `total`, reading `clock`.
pub fn tracker_at(api: &str, total: Duration, clock: &Arc<FixedClock>) -> GitHubTracker {
    let settings = GitHubSettings {
        total_timeout: total,
        ..GitHubSettings::new(api)
    };
    GitHubTracker::new(settings, clock.clone()).unwrap()
}

pub fn token(text: &str) -> TrackerToken {
    TrackerToken::parse(text).unwrap()
}

pub fn repo() -> TrackerRepo {
    TrackerRepo::parse(REPO).unwrap()
}

pub fn login(text: &str) -> ExternalLogin {
    ExternalLogin::parse(text).unwrap()
}

pub fn at(number: u64) -> IssueAt {
    IssueAt {
        repo: repo(),
        number: IssueNumber::new(number).unwrap(),
    }
}

/// Board 3 of the organization `acme`.
pub fn board() -> Board {
    Board {
        owner: login("acme"),
        number: 3,
        owner_type: BoardOwnerType::Organization,
    }
}

/// A graph answer whose data is `data`.
pub fn graph(data: &Value) -> HttpAnswer {
    HttpAnswer::new(200, &serde_json::json!({ "data": data }).to_string())
}

/// A graph answer refused with one error of `kind` saying `message`.
pub fn graph_error(kind: &str, message: &str) -> HttpAnswer {
    HttpAnswer::new(
        200,
        &serde_json::json!({ "data": null, "errors": [{ "type": kind, "message": message }] })
            .to_string(),
    )
}

/// Every string value of the variables of a graph request.
pub fn variable_values(request: &Value) -> Vec<String> {
    request["variables"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect()
}
