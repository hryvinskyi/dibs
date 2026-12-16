//! The slot holds that wait for a workflow run, ended once the run finished in one repository.
//!
//! A hold names a workflow and a commit, as often abbreviated as not, and no repository. The
//! commit is resolved once, in the first repository that holds it, and kept: the tracker lists
//! runs by the full name, and only that repository is asked for them from then on. Only the
//! latest run of the hold's own workflow for that commit, once completed, ends the hold, under the
//! commit as the hold names it. A run that never appears leaves the hold to its expiry.

use async_trait::async_trait;

use yw_domain::commit::CommitSha;
use yw_domain::slot::{Liveness, SlotName, WorkflowName};
use yw_domain::tracker::{TrackerRepo, finished_run_of};

use super::Forge;
use super::record::answered;
use crate::ports::ResolvedCommit;
use crate::use_cases::reader_pass::{PassRun, PassStep, StepFault, StepResult};
use crate::use_cases::slots::{RunFinishedInput, Scene};
use crate::work::Work;

/// A hold that waits for a run: its slot, and the workflow and commit it names.
struct RunHold {
    slot: SlotName,
    workflow: WorkflowName,
    sha: CommitSha,
}

/// Ends the holds whose run finished in one repository.
pub(super) struct HoldsStep<'a> {
    forge: &'a Forge,
    repo: TrackerRepo,
}

impl<'a> HoldsStep<'a> {
    pub(super) const fn new(forge: &'a Forge, repo: TrackerRepo) -> Self {
        Self { forge, repo }
    }

    /// Where the commit a hold names as `named` lives and its full name: kept, or asked of this
    /// repository and kept; `None` when this repository holds none or did not answer.
    async fn resolved(
        &self,
        run: &mut PassRun<'_>,
        named: &CommitSha,
    ) -> Result<Option<ResolvedCommit>, StepFault> {
        let forge = self.forge;
        let kept = {
            let mut read = forge.store.read().await?;
            read.forge_commit(run.project, named).await?
        };
        if kept.is_some() {
            return Ok(kept);
        }
        let repo = &self.repo;
        let result = forge.reads.resolve_commit(&run.token, repo, named).await;
        let what = || format!("commit {repo}@{named}");
        let Some(Some(full)) = answered(run, what, result)? else {
            return Ok(None);
        };
        let resolved = ResolvedCommit {
            repo: repo.clone(),
            sha: full,
        };
        let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
        work.put_forge_commit(run.project, named, &resolved).await?;
        work.commit_quietly().await?;
        Ok(Some(resolved))
    }
}

#[async_trait]
impl PassStep for HoldsStep<'_> {
    fn name(&self) -> String {
        format!("holds {}", self.repo)
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let forge = self.forge;
        let board = {
            let mut read = forge.store.read().await?;
            read.slot_board(run.project).await?
        };
        let holds: Vec<RunHold> = board
            .holds
            .into_iter()
            .filter_map(|hold| match hold.liveness {
                Liveness::UntilRun { workflow, sha } => Some(RunHold {
                    slot: hold.slot,
                    workflow,
                    sha,
                }),
                Liveness::Session | Liveness::Run { .. } => None,
            })
            .collect();
        for hold in holds {
            let Some(resolved) = self.resolved(run, &hold.sha).await? else {
                continue;
            };
            if resolved.repo != self.repo {
                continue;
            }
            let repo = &self.repo;
            let result = forge
                .reads
                .workflow_runs(&run.token, repo, &resolved.sha)
                .await;
            let what = || format!("runs {repo}@{}", resolved.sha);
            let Some(runs) = answered(run, what, result)? else {
                continue;
            };
            let Some(conclusion) = finished_run_of(&runs, &hold.workflow, &resolved.sha) else {
                continue;
            };
            let now = forge.clock.now();
            let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
            let mut scene = Scene::load(&mut work, &forge.hot_rules, now).await?;
            let finished = RunFinishedInput {
                slot: hold.slot,
                workflow: hold.workflow,
                sha: hold.sha,
                conclusion,
            };
            forge
                .runs
                .apply(&mut work, &mut scene, &finished, now)
                .await?;
            work.commit(&*forge.notifier).await?;
        }
        Ok(())
    }
}
