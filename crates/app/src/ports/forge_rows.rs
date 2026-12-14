//! The rows the store keeps of the pull requests the forge read: each one as it was last seen,
//! with the version tag of that answer, the end yw recorded of it and what yw was last told of
//! whether it merges cleanly.

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::tracker::{IssueNumber, PullEnd, TrackerRepo};

use super::store::StoreResult;
use super::tracker_reads::{Etag, ForgePull};

/// A pull request the forge read, with what yw made of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenPull {
    /// The pull request as last read.
    pub pull: ForgePull,
    /// The version tag of the answer it was last read alone from; `None` before it was.
    pub etag: Option<Etag>,
    /// The end yw recorded of it; `None` while it has none recorded.
    pub reported: Option<PullEnd>,
    /// Whether it merges cleanly, as yw was last told; `None` before yw was.
    pub mergeable_told: Option<bool>,
}

/// The pull requests the forge read.
#[async_trait]
pub trait ForgeRows: Send {
    /// Pull request `number` of `repo`, as last stored.
    async fn forge_pull(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        number: IssueNumber,
    ) -> StoreResult<Option<SeenPull>>;
    /// Stores the pull request in place of the one of its repository and number.
    async fn put_forge_pull(&mut self, project: ProjectId, seen: &SeenPull) -> StoreResult<()>;
    /// Every pull request of `repo` stored as open, by number.
    async fn open_forge_pulls(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<SeenPull>>;
}
