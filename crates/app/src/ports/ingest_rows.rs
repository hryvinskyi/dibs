//! The rows the store keeps of what the reading of the tracker found, beyond where each reading
//! left off: each deployment seen, each answer of whether one commit contains another, each
//! merged pull request of each item it is the work of, with the commit it was merged as or whether
//! it is still to be read, and each environment a commit reached.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::Environment;
use yw_domain::tracker::{IssueNumber, TrackerRepo};

use super::store::StoreResult;
use super::tracker_reads::Etag;

/// How far a deployment got, as its statuses said so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeploymentProgress {
    /// No status said it ended.
    Pending,
    /// A status said it succeeded.
    Succeeded,
    /// A status said it failed, could not run, or was replaced before it succeeded.
    Ended,
}

/// A deployment of a tracked repository the reading saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenDeployment {
    /// The repository.
    pub repo: TrackerRepo,
    /// The tracker's id of it.
    pub id: u64,
    /// Where it was deployed.
    pub environment: Environment,
    /// The commit deployed.
    pub commit: CommitSha,
    /// When it was made.
    pub created_at: OffsetDateTime,
    /// How far it got.
    pub progress: DeploymentProgress,
    /// The version tag of its statuses as last read; `None` before they were.
    pub statuses_etag: Option<Etag>,
}

/// A merged pull request of a tracked repository, as the work of one item. One that is the work of
/// several items is kept once for each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedPull {
    /// The repository.
    pub repo: TrackerRepo,
    /// Its number.
    pub number: IssueNumber,
    /// The item it is the work of.
    pub item: ItemId,
    /// The commit it was merged as; `None` while it is unread, and for good once the tracker says
    /// the pull was not merged.
    pub merge_commit: Option<CommitSha>,
    /// The version tag of the answer that said so.
    pub etag: Option<Etag>,
    /// When the tracker last refused to show the pull, while its merge commit is unread and a
    /// later pass reads it again; `None` once the tracker answered.
    pub unread_at: Option<OffsetDateTime>,
}

/// What the reading of the tracker found.
#[async_trait]
pub trait TrackerIngestRows: Send {
    /// The deployment of `repo` of this id, as stored.
    async fn tracker_deployment(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        id: u64,
    ) -> StoreResult<Option<SeenDeployment>>;
    /// Stores the deployment in place of the one of its id.
    async fn put_tracker_deployment(
        &mut self,
        project: ProjectId,
        deployment: &SeenDeployment,
    ) -> StoreResult<()>;
    /// Every pending deployment of the project made at `since` or later, oldest first.
    async fn pending_tracker_deployments(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<SeenDeployment>>;
    /// The newest deployment of `repo` that succeeded, of each environment, by environment.
    async fn latest_tracker_deployments(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<SeenDeployment>>;
    /// Whether `within` contains `commit` in `repo`, as the tracker answered it; `None` when it
    /// was never asked.
    async fn tracker_commit_check(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
        within: &CommitSha,
    ) -> StoreResult<Option<bool>>;
    /// Stores the tracker's answer of whether `within` contains `commit` in `repo`.
    async fn put_tracker_commit_check(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
        within: &CommitSha,
        contained: bool,
    ) -> StoreResult<()>;
    /// The merged pull request `number` of `repo` as stored for each item it is the work of, by
    /// item.
    async fn tracker_pull_items(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        number: IssueNumber,
    ) -> StoreResult<Vec<MergedPull>>;
    /// Stores the pull request in place of the one of its repository, number and item.
    ///
    /// The transaction fails to commit when its item is not an item of the project.
    async fn put_tracker_pull(&mut self, project: ProjectId, pull: &MergedPull) -> StoreResult<()>;
    /// At most `limit` merged pull requests of the project whose merge commit is unread, the one
    /// refused longest ago first, then by repository, number and item.
    async fn unread_tracker_pulls(
        &mut self,
        project: ProjectId,
        limit: usize,
    ) -> StoreResult<Vec<MergedPull>>;
    /// Every merged pull request of the item stored, by repository and number.
    async fn tracker_pulls_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<MergedPull>>;
    /// Every merged pull request of `repo` stored with its merge commit, by number and item.
    async fn tracker_pulls_in(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<MergedPull>>;
    /// Stores that `commit` of `repo` reached `environment` at `at`; a reach stored already keeps
    /// its first time.
    async fn put_tracker_reached(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
        environment: &Environment,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Every environment `commit` of `repo` reached, by name.
    async fn tracker_reached(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> StoreResult<Vec<Environment>>;
}
