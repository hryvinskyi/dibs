//! What the reading of the tracker found, in the in-memory store: each deployment seen, each
//! answer of whether one commit contains another, each merged pull request of each item with its
//! merge commit, and each environment a commit reached.

use std::collections::BTreeMap;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::Environment;
use yw_domain::tracker::{IssueNumber, TrackerRepo};

use super::MemoryTx;
use crate::ports::{
    DeploymentProgress, MergedPull, SeenDeployment, StoreResult, TrackerIngestRows,
};

type CommitKey = (ProjectId, String, CommitSha);

/// Every project's findings.
#[derive(Debug, Clone, Default)]
pub(super) struct IngestState {
    deployments: BTreeMap<(ProjectId, String, u64), SeenDeployment>,
    checks: BTreeMap<(ProjectId, String, CommitSha, CommitSha), bool>,
    pulls: BTreeMap<(ProjectId, String, IssueNumber, ItemId), MergedPull>,
    reached: BTreeMap<CommitKey, BTreeMap<Environment, OffsetDateTime>>,
}

impl IngestState {
    /// The item of every merged pull request.
    pub(super) fn pull_items(&self) -> impl Iterator<Item = (ProjectId, ItemId)> + '_ {
        self.pulls
            .keys()
            .map(|(project, _, _, item)| (*project, *item))
    }
}

fn key(repo: &TrackerRepo) -> String {
    repo.as_str().to_owned()
}

#[async_trait]
impl TrackerIngestRows for MemoryTx {
    async fn tracker_deployment(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        id: u64,
    ) -> StoreResult<Option<SeenDeployment>> {
        Ok(self
            .work
            .ingest
            .deployments
            .get(&(project, key(repo), id))
            .cloned())
    }

    async fn put_tracker_deployment(
        &mut self,
        project: ProjectId,
        deployment: &SeenDeployment,
    ) -> StoreResult<()> {
        self.work.ingest.deployments.insert(
            (project, key(&deployment.repo), deployment.id),
            deployment.clone(),
        );
        Ok(())
    }

    async fn pending_tracker_deployments(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<SeenDeployment>> {
        let mut pending: Vec<SeenDeployment> = self
            .work
            .ingest
            .deployments
            .iter()
            .filter(|((p, _, _), seen)| {
                *p == project
                    && seen.progress == DeploymentProgress::Pending
                    && seen.created_at >= since
            })
            .map(|(_, seen)| seen.clone())
            .collect();
        pending.sort_by(|a, b| {
            (a.created_at, a.repo.as_str(), a.id).cmp(&(b.created_at, b.repo.as_str(), b.id))
        });
        Ok(pending)
    }

    async fn latest_tracker_deployments(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<SeenDeployment>> {
        let mut latest: BTreeMap<Environment, SeenDeployment> = BTreeMap::new();
        for ((p, held, _), seen) in &self.work.ingest.deployments {
            if *p != project || *held != key(repo) || seen.progress != DeploymentProgress::Succeeded
            {
                continue;
            }
            let newer = latest
                .get(&seen.environment)
                .is_none_or(|known| (seen.created_at, seen.id) > (known.created_at, known.id));
            if newer {
                latest.insert(seen.environment.clone(), seen.clone());
            }
        }
        Ok(latest.into_values().collect())
    }

    async fn tracker_commit_check(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
        within: &CommitSha,
    ) -> StoreResult<Option<bool>> {
        Ok(self
            .work
            .ingest
            .checks
            .get(&(project, key(repo), commit.clone(), within.clone()))
            .copied())
    }

    async fn put_tracker_commit_check(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
        within: &CommitSha,
        contained: bool,
    ) -> StoreResult<()> {
        self.work.ingest.checks.insert(
            (project, key(repo), commit.clone(), within.clone()),
            contained,
        );
        Ok(())
    }

    async fn tracker_pull_items(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        number: IssueNumber,
    ) -> StoreResult<Vec<MergedPull>> {
        Ok(self
            .work
            .ingest
            .pulls
            .iter()
            .filter(|((p, held, n, _), _)| *p == project && *held == key(repo) && *n == number)
            .map(|(_, pull)| pull.clone())
            .collect())
    }

    async fn put_tracker_pull(&mut self, project: ProjectId, pull: &MergedPull) -> StoreResult<()> {
        self.work.ingest.pulls.insert(
            (project, key(&pull.repo), pull.number, pull.item),
            pull.clone(),
        );
        Ok(())
    }

    async fn unread_tracker_pulls(
        &mut self,
        project: ProjectId,
        limit: usize,
    ) -> StoreResult<Vec<MergedPull>> {
        let mut unread: Vec<(OffsetDateTime, &MergedPull)> = self
            .work
            .ingest
            .pulls
            .iter()
            .filter(|((p, _, _, _), _)| *p == project)
            .filter_map(|(_, pull)| pull.unread_at.map(|at| (at, pull)))
            .collect();
        unread.sort_by_key(|(at, _)| *at);
        Ok(unread
            .into_iter()
            .take(limit)
            .map(|(_, pull)| pull.clone())
            .collect())
    }

    async fn tracker_pulls_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<MergedPull>> {
        Ok(self
            .work
            .ingest
            .pulls
            .iter()
            .filter(|((p, _, _, held), _)| *p == project && *held == item)
            .map(|(_, pull)| pull.clone())
            .collect())
    }

    async fn tracker_pulls_in(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<MergedPull>> {
        Ok(self
            .work
            .ingest
            .pulls
            .iter()
            .filter(|((p, held, _, _), pull)| {
                *p == project && *held == key(repo) && pull.merge_commit.is_some()
            })
            .map(|(_, pull)| pull.clone())
            .collect())
    }

    async fn put_tracker_reached(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
        environment: &Environment,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        self.work
            .ingest
            .reached
            .entry((project, key(repo), commit.clone()))
            .or_default()
            .entry(environment.clone())
            .or_insert(at);
        Ok(())
    }

    async fn tracker_reached(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> StoreResult<Vec<Environment>> {
        Ok(self
            .work
            .ingest
            .reached
            .get(&(project, key(repo), commit.clone()))
            .map(|reached| reached.keys().cloned().collect())
            .unwrap_or_default())
    }
}
