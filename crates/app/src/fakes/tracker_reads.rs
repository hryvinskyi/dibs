//! Stand-ins for the outside tracker's reads by the ingest and the forge. Each answers from what
//! the test put in, filtered and ordered as the real adapter promises (by state, by time, newest
//! first), records every call with the token's text, gives every answer the allowance the test
//! set, and answers the next call with the failure the test queued. A listing's version tag
//! changes whenever the test changes what it lists, so a read sent with the current tag is
//! answered unchanged.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::member::ExternalLogin;
use yw_domain::radar::CommitSha;
use yw_domain::settings::Board;
use yw_domain::tracker::{CommentMarker, TrackerRepo};

use crate::ports::{
    Allowance, BoardRow, Conditional, ConditionalRead, Deployment, DeploymentStatus, Etag,
    ForgePull, IssueAt, IssueListing, IssueState, ListedState, MOST_PULL_FILES, PullRead, Read,
    TrackedComment, TrackedIssue, TrackerError, TrackerForge, TrackerIngest,
};
use crate::tracker_token::TrackerToken;

/// A read made of a stand-in, with the token's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadCall {
    /// The token.
    pub token: String,
    /// What was read, such as `issues acme/widgets`.
    pub what: String,
    /// The version tag it was sent with.
    pub etag: Option<String>,
}

/// What the ingest's stand-in holds.
#[derive(Debug, Default)]
struct IngestState {
    issues: Vec<(TrackerRepo, TrackedIssue)>,
    comments: Vec<(TrackerRepo, TrackedComment)>,
    rows: Vec<BoardRow>,
    actors: Vec<(IssueAt, ExternalLogin)>,
    deployments: Vec<(TrackerRepo, Deployment)>,
    statuses: Vec<(u64, Vec<DeploymentStatus>)>,
    contained: Vec<(CommitSha, CommitSha)>,
    merged: Vec<(IssueAt, CommitSha)>,
    failures: VecDeque<TrackerError>,
    allowance: Allowance,
    version: u64,
    calls: Vec<ReadCall>,
}

/// The stand-in for what the ingest reads.
#[derive(Debug, Default)]
pub struct FakeIngest {
    state: Mutex<IngestState>,
}

impl FakeIngest {
    fn with<T>(&self, change: impl FnOnce(&mut IngestState) -> T) -> T {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.version += 1;
        change(&mut state)
    }

    /// `repo` holds `issue`, in place of the one of its number.
    pub fn issue(&self, repo: &TrackerRepo, issue: TrackedIssue) {
        self.with(|state| {
            state
                .issues
                .retain(|(held, kept)| held != repo || kept.number != issue.number);
            state.issues.push((repo.clone(), issue));
        });
    }

    /// `repo` holds `comment`.
    pub fn comment(&self, repo: &TrackerRepo, comment: TrackedComment) {
        self.with(|state| state.comments.push((repo.clone(), comment)));
    }

    /// The board holds `row`.
    pub fn row(&self, row: BoardRow) {
        self.with(|state| state.rows.push(row));
    }

    /// `login` last moved the row of `issue`.
    pub fn moved_by(&self, issue: IssueAt, login: ExternalLogin) {
        self.with(|state| {
            state.actors.retain(|(held, _)| *held != issue);
            state.actors.push((issue, login));
        });
    }

    /// `repo` holds `deployment`, with `statuses`, newest first.
    pub fn deployment(
        &self,
        repo: &TrackerRepo,
        deployment: Deployment,
        statuses: Vec<DeploymentStatus>,
    ) {
        self.with(|state| {
            state.statuses.push((deployment.id, statuses));
            state.deployments.push((repo.clone(), deployment));
        });
    }

    /// `commit` is contained in `within`.
    pub fn contains_commit(&self, commit: CommitSha, within: CommitSha) {
        self.with(|state| state.contained.push((commit, within)));
    }

    /// Pull request `pull` was merged as `commit`.
    pub fn merged(&self, pull: IssueAt, commit: CommitSha) {
        self.with(|state| {
            state.merged.retain(|(held, _)| *held != pull);
            state.merged.push((pull, commit));
        });
    }

    /// The next call answers `failure`.
    pub fn fail_next(&self, failure: TrackerError) {
        self.with(|state| state.failures.push_back(failure));
    }

    /// Every answer reports `allowance`.
    pub fn allowance(&self, allowance: Allowance) {
        self.with(|state| state.allowance = allowance);
    }

    /// Every call so far.
    pub fn calls(&self) -> Vec<ReadCall> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .calls
            .clone()
    }

    /// Records the call and answers its failure, if one is queued, or what `answer` reads.
    fn call<T>(
        &self,
        token: &TrackerToken,
        what: String,
        etag: Option<&Etag>,
        answer: impl FnOnce(&IngestState) -> T,
    ) -> Result<(Read<T>, String), TrackerError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.calls.push(ReadCall {
            token: token.expose().to_owned(),
            what,
            etag: etag.map(|etag| etag.as_str().to_owned()),
        });
        if let Some(failure) = state.failures.pop_front() {
            return Err(failure);
        }
        let read = Read {
            value: answer(&state),
            allowance: state.allowance,
        };
        Ok((read, format!("v{}", state.version)))
    }
}

/// `read` as a conditional answer under the tag `current`.
fn conditional<T>(
    read: Result<(Read<T>, String), TrackerError>,
    etag: Option<&Etag>,
) -> ConditionalRead<T> {
    let (read, current) = read?;
    if etag.is_some_and(|etag| etag.as_str() == current) {
        return Ok(Read {
            value: Conditional::Unchanged,
            allowance: read.allowance,
        });
    }
    Ok(Read {
        value: Conditional::Changed {
            value: read.value,
            etag: Etag::parse(&current).ok(),
        },
        allowance: read.allowance,
    })
}

fn since_ok(at: OffsetDateTime, since: Option<OffsetDateTime>) -> bool {
    since.is_none_or(|since| at >= since)
}

#[async_trait]
impl TrackerIngest for FakeIngest {
    async fn issues(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        listing: &IssueListing,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<TrackedIssue>> {
        let read = self.call(token, format!("issues {repo}"), etag, |state| {
            let mut issues: Vec<TrackedIssue> = state
                .issues
                .iter()
                .filter(|(held, _)| held == repo)
                .map(|(_, issue)| issue)
                .filter(|issue| match listing.state {
                    ListedState::All => true,
                    ListedState::Open => issue.state == IssueState::Open,
                    ListedState::Closed => issue.state == IssueState::Closed,
                })
                .filter(|issue| since_ok(issue.updated_at, listing.since))
                .cloned()
                .collect();
            issues.sort_by_key(|entry| std::cmp::Reverse(entry.updated_at));
            issues
        });
        conditional(read, etag)
    }

    async fn comments(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        since: OffsetDateTime,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<TrackedComment>> {
        let read = self.call(token, format!("comments {repo}"), etag, |state| {
            let mut comments: Vec<TrackedComment> = state
                .comments
                .iter()
                .filter(|(held, comment)| held == repo && comment.updated_at >= since)
                .map(|(_, comment)| comment.clone())
                .collect();
            comments.sort_by_key(|entry| std::cmp::Reverse(entry.updated_at));
            comments
        });
        conditional(read, etag)
    }

    async fn board_rows(
        &self,
        token: &TrackerToken,
        board: &Board,
    ) -> Result<Read<Vec<BoardRow>>, TrackerError> {
        let what = format!("rows {}/{}", board.owner, board.number);
        self.call(token, what, None, |state| state.rows.clone())
            .map(|(read, _)| read)
    }

    async fn status_actor(
        &self,
        token: &TrackerToken,
        _board: &Board,
        issue: &IssueAt,
    ) -> Result<Read<Option<ExternalLogin>>, TrackerError> {
        let what = format!("actor {}#{}", issue.repo, issue.number);
        self.call(token, what, None, |state| {
            state
                .actors
                .iter()
                .find(|(held, _)| held == issue)
                .map(|(_, login)| login.clone())
        })
        .map(|(read, _)| read)
    }

    async fn deployments(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        since: OffsetDateTime,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<Deployment>> {
        let read = self.call(token, format!("deployments {repo}"), etag, |state| {
            let mut deployments: Vec<Deployment> = state
                .deployments
                .iter()
                .filter(|(held, deployment)| held == repo && deployment.created_at >= since)
                .map(|(_, deployment)| deployment.clone())
                .collect();
            deployments.sort_by_key(|entry| std::cmp::Reverse(entry.created_at));
            deployments
        });
        conditional(read, etag)
    }

    async fn deployment_statuses(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        deployment: u64,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<DeploymentStatus>> {
        let what = format!("statuses {repo} {deployment}");
        let read = self.call(token, what, etag, |state| {
            state
                .statuses
                .iter()
                .find(|(id, _)| *id == deployment)
                .map(|(_, statuses)| statuses.clone())
                .unwrap_or_default()
        });
        conditional(read, etag)
    }

    async fn merge_commit(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Option<CommitSha>> {
        let what = format!("pull {}#{}", pull.repo, pull.number);
        let read = self.call(token, what, etag, |state| {
            state
                .merged
                .iter()
                .find(|(held, _)| held == pull)
                .map(|(_, commit)| commit.clone())
        });
        conditional(read, etag)
    }

    async fn contains(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
        within: &CommitSha,
    ) -> Result<Read<bool>, TrackerError> {
        let what = format!("compare {repo} {commit}...{within}");
        self.call(token, what, None, |state| {
            commit == within
                || state
                    .contained
                    .iter()
                    .any(|(held, around)| held == commit && around == within)
        })
        .map(|(read, _)| read)
    }
}

/// What the forge's stand-in holds.
#[derive(Debug, Default)]
struct ForgeState {
    comments: Vec<(IssueAt, String)>,
    pulls: Vec<PullRead>,
    files: Vec<(IssueAt, Vec<String>)>,
    failures: VecDeque<TrackerError>,
    calls: Vec<ReadCall>,
}

/// The stand-in for what the forge reads and writes. A comment it is asked to post is kept, its
/// marker at its end, and found again by that marker. Pull requests and their files are answered
/// as the test put them, never unchanged.
#[derive(Debug, Default)]
pub struct FakeForge {
    state: Mutex<ForgeState>,
}

impl FakeForge {
    fn lock(&self) -> std::sync::MutexGuard<'_, ForgeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next call answers `failure`.
    pub fn fail_next(&self, failure: TrackerError) {
        self.lock().failures.push_back(failure);
    }

    /// Keeps `pull` in place of the pull request of its repository and number.
    pub fn put_pull(&self, pull: PullRead) {
        let mut state = self.lock();
        state.pulls.retain(|held| {
            (&held.pull.repo, held.pull.number) != (&pull.pull.repo, pull.pull.number)
        });
        state.pulls.push(pull);
    }

    /// Keeps `files` as the paths pull request `pull` changed.
    pub fn put_files(&self, pull: &IssueAt, files: Vec<String>) {
        let mut state = self.lock();
        state.files.retain(|(held, _)| held != pull);
        state.files.push((pull.clone(), files));
    }

    /// The comments posted on `pull`, oldest first, each with its marker.
    pub fn comments_on(&self, pull: &IssueAt) -> Vec<String> {
        self.lock()
            .comments
            .iter()
            .filter(|(held, _)| held == pull)
            .map(|(_, body)| body.clone())
            .collect()
    }

    /// Every call so far.
    pub fn calls(&self) -> Vec<ReadCall> {
        self.lock().calls.clone()
    }

    fn record(
        &self,
        token: &TrackerToken,
        what: String,
        etag: Option<&Etag>,
    ) -> Result<std::sync::MutexGuard<'_, ForgeState>, TrackerError> {
        let mut state = self.lock();
        state.calls.push(ReadCall {
            token: token.expose().to_owned(),
            what,
            etag: etag.map(|etag| etag.as_str().to_owned()),
        });
        match state.failures.pop_front() {
            Some(failure) => Err(failure),
            None => Ok(state),
        }
    }
}

/// An answer of the forge's stand-in, which reports no allowance.
fn answered<T>(value: T) -> Read<T> {
    Read {
        value,
        allowance: Allowance::default(),
    }
}

#[async_trait]
impl TrackerForge for FakeForge {
    async fn pull_requests(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        state: ListedState,
        floor: Option<OffsetDateTime>,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<ForgePull>> {
        let held = self.record(token, format!("pulls {repo}"), etag)?;
        let mut pulls: Vec<ForgePull> = held
            .pulls
            .iter()
            .map(|read| read.pull.clone())
            .filter(|pull| &pull.repo == repo)
            .filter(|pull| match state {
                ListedState::Open => pull.end.is_none(),
                ListedState::Closed => pull.end.is_some(),
                ListedState::All => true,
            })
            .filter(|pull| floor.is_none_or(|floor| pull.updated_at >= floor))
            .collect();
        pulls.sort_by_key(|pull| std::cmp::Reverse(pull.updated_at));
        Ok(answered(Conditional::Changed {
            value: pulls,
            etag: None,
        }))
    }

    async fn pull_request(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        etag: Option<&Etag>,
    ) -> ConditionalRead<PullRead> {
        let held = self.record(token, format!("pull {}#{}", pull.repo, pull.number), etag)?;
        let found = held
            .pulls
            .iter()
            .find(|read| read.pull.repo == pull.repo && read.pull.number == pull.number)
            .cloned()
            .ok_or_else(|| TrackerError::Refused {
                reason: "no such pull request".to_owned(),
            })?;
        Ok(answered(Conditional::Changed {
            value: found,
            etag: None,
        }))
    }

    async fn pull_files(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
    ) -> Result<Read<Vec<String>>, TrackerError> {
        let held = self.record(token, format!("files {}#{}", pull.repo, pull.number), None)?;
        let files = held
            .files
            .iter()
            .find(|(at, _)| at == pull)
            .map(|(_, files)| files.iter().take(MOST_PULL_FILES).cloned().collect())
            .unwrap_or_default();
        Ok(answered(files))
    }

    async fn comment_on_pull_request(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        body: &str,
        marker: &CommentMarker,
    ) -> Result<(), TrackerError> {
        let what = format!("comment {}#{}", pull.repo, pull.number);
        let mut state = self.record(token, what, None)?;
        state
            .comments
            .push((pull.clone(), format!("{body}\n\n{}", marker.as_str())));
        Ok(())
    }

    async fn find_marked_pull_request_comment(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        marker: &CommentMarker,
    ) -> Result<bool, TrackerError> {
        let what = format!("find comment {}#{}", pull.repo, pull.number);
        let state = self.record(token, what, None)?;
        Ok(state
            .comments
            .iter()
            .any(|(held, body)| held == pull && body.contains(marker.as_str())))
    }
}
