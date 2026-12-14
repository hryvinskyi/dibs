//! The pull requests the forge read, in the in-memory store: each one as last seen, by project,
//! repository and number.

use std::collections::BTreeMap;

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::tracker::{IssueNumber, TrackerRepo};

use super::MemoryTx;
use crate::ports::{ForgeRows, SeenPull, StoreResult};

/// Every project's pull requests.
#[derive(Debug, Clone, Default)]
pub(super) struct ForgeState {
    pulls: BTreeMap<(ProjectId, TrackerRepo, IssueNumber), SeenPull>,
}

#[async_trait]
impl ForgeRows for MemoryTx {
    async fn forge_pull(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        number: IssueNumber,
    ) -> StoreResult<Option<SeenPull>> {
        Ok(self
            .work
            .forge
            .pulls
            .get(&(project, repo.clone(), number))
            .cloned())
    }

    async fn put_forge_pull(&mut self, project: ProjectId, seen: &SeenPull) -> StoreResult<()> {
        self.work.forge.pulls.insert(
            (project, seen.pull.repo.clone(), seen.pull.number),
            seen.clone(),
        );
        Ok(())
    }

    async fn open_forge_pulls(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<SeenPull>> {
        Ok(self
            .work
            .forge
            .pulls
            .iter()
            .filter(|((p, r, _), seen)| *p == project && r == repo && seen.pull.end.is_none())
            .map(|(_, seen)| seen.clone())
            .collect())
    }
}
