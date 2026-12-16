//! What each branch of a live claim changes against its base in one repository, recorded as the
//! claim's footprint there.

use async_trait::async_trait;

use yw_domain::claim::Claim;
use yw_domain::radar::{BranchName, FootprintBase, FootprintReport};
use yw_domain::settings::TrackedRepo;

use super::Forge;
use super::record::{answered, own_branch};
use crate::ports::{BranchMeasure, ComparedBranch, Conditional, DefaultBranch, Etag, SeenPull};
use crate::use_cases::radar::FootprintRecorded;
use crate::use_cases::reader_pass::{PassRun, PassStep, StepFault, StepResult};
use crate::work::Work;

/// What a comparison came to.
enum Compared {
    /// It could not be had; the next pass asks again.
    Unknown,
    /// The tracker has no such branch any more; the last footprint stands until the claim ends.
    Gone,
    /// It is what the tag of the last comparison stands for, and was recorded then.
    Unchanged,
    /// It changed since the last comparison.
    Measured(BranchMeasure, Option<Etag>),
}

/// Measures one repository's claimed branches.
pub(super) struct FootprintsStep<'a> {
    forge: &'a Forge,
    tracked: TrackedRepo,
}

impl<'a> FootprintsStep<'a> {
    pub(super) const fn new(forge: &'a Forge, tracked: TrackedRepo) -> Self {
        Self { forge, tracked }
    }

    /// The repository's default branch, read once a step with the tag of the last answer; `None`
    /// when it could not be had.
    async fn default_branch(&self, run: &mut PassRun<'_>) -> Result<Option<BranchName>, StepFault> {
        let forge = self.forge;
        let repo = &self.tracked.repo;
        let kept = {
            let mut read = forge.store.read().await?;
            read.forge_default_branch(run.project, repo).await?
        };
        let result = forge
            .reads
            .default_branch(
                &run.token,
                repo,
                kept.as_ref().and_then(|kept| kept.etag.as_ref()),
            )
            .await;
        let what = || format!("default branch {repo}");
        match answered(run, what, result)? {
            None => Ok(None),
            Some(Conditional::Unchanged) => {
                if kept.is_none() {
                    run.could_not_read(format!("default branch {repo}"));
                }
                Ok(kept.map(|kept| kept.name))
            }
            Some(Conditional::Changed { value, etag }) => {
                let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
                let branch = DefaultBranch {
                    name: value.clone(),
                    etag,
                };
                work.put_forge_default_branch(run.project, repo, &branch)
                    .await?;
                work.commit_quietly().await?;
                Ok(Some(value))
            }
        }
    }

    /// What `compared` changes, asked with the tag of its last comparison.
    async fn compare(
        &self,
        run: &mut PassRun<'_>,
        compared: &ComparedBranch,
    ) -> Result<Compared, StepFault> {
        let forge = self.forge;
        let repo = &self.tracked.repo;
        let etag = {
            let mut read = forge.store.read().await?;
            read.forge_comparison(run.project, repo, compared).await?
        };
        let result = forge
            .reads
            .compare(
                &run.token,
                repo,
                &compared.base,
                &compared.branch,
                etag.as_ref(),
            )
            .await;
        let what = || format!("compare {repo} {}...{}", compared.base, compared.branch);
        Ok(match answered(run, what, result)? {
            None => Compared::Unknown,
            Some(Conditional::Unchanged) if etag.is_none() => {
                run.could_not_read(format!(
                    "compare {repo} {}...{}",
                    compared.base, compared.branch
                ));
                Compared::Unknown
            }
            Some(Conditional::Unchanged) => Compared::Unchanged,
            Some(Conditional::Changed { value: None, .. }) => Compared::Gone,
            Some(Conditional::Changed {
                value: Some(measure),
                etag,
            }) => Compared::Measured(measure, etag),
        })
    }

    /// Records `measure` as the footprint of `claim` on `compared`, and keeps the comparison's
    /// tag once the footprint is stored, in one unit.
    async fn record(
        &self,
        run: &PassRun<'_>,
        claim: &Claim,
        compared: &ComparedBranch,
        measure: BranchMeasure,
        etag: Option<Etag>,
    ) -> StepResult {
        let forge = self.forge;
        let report = FootprintReport {
            item: claim.item,
            repo: self.tracked.id.clone(),
            branch: compared.branch.clone(),
            base: FootprintBase {
                branch: compared.base.clone(),
                sha: measure.base_sha,
                at: measure.base_at,
            },
            paths: measure.paths,
            truncated: measure.truncated,
        };
        let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
        let recorded = forge
            .footprints
            .apply(&mut work, run.settings, &report)
            .await?;
        match (recorded, etag) {
            (FootprintRecorded::Stored { .. }, Some(etag)) => {
                work.put_forge_comparison(run.project, &self.tracked.repo, compared, &etag)
                    .await?;
            }
            (FootprintRecorded::Stored { .. }, None) => {}
            (FootprintRecorded::NotStored(why), _) => {
                tracing::info!(item = %claim.item, branch = %compared.branch, why = ?why, "a measured branch was not kept as a footprint");
            }
        }
        work.commit(&*forge.notifier).await?;
        Ok(())
    }
}

/// The base `branch` is measured against: the base of the open pull request from the
/// repository's own branch of that name, never a fork's.
fn pull_base(open: &[SeenPull], branch: &BranchName) -> Option<BranchName> {
    open.iter()
        .find(|seen| own_branch(&seen.pull).as_ref() == Some(branch))
        .and_then(|seen| BranchName::parse(&seen.pull.base_ref).ok())
}

#[async_trait]
impl PassStep for FootprintsStep<'_> {
    fn name(&self) -> String {
        format!("footprints {}", self.tracked.repo)
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let forge = self.forge;
        let now = forge.clock.now();
        let stale_after = run.settings.stale_after();
        let (claims, open) = {
            let mut read = forge.store.read().await?;
            let claims: Vec<Claim> = read
                .claims(run.project)
                .await?
                .into_iter()
                .filter(|claim| claim.is_live(now, stale_after))
                .collect();
            let open = read
                .open_forge_pulls(run.project, &self.tracked.repo)
                .await?;
            (claims, open)
        };
        let mut default: Option<Option<BranchName>> = None;
        let mut measured = Vec::new();
        let mut whole = true;
        for claim in &claims {
            let Some(branch) = claim.branch(&self.tracked.id) else {
                continue;
            };
            let base = match pull_base(&open, branch) {
                Some(base) => Some(base),
                None => {
                    if default.is_none() {
                        default = Some(self.default_branch(run).await?);
                    }
                    default.clone().flatten()
                }
            };
            let Some(base) = base else {
                whole = false;
                continue;
            };
            let compared = ComparedBranch {
                base,
                branch: branch.clone(),
            };
            match self.compare(run, &compared).await? {
                Compared::Unknown => whole = false,
                Compared::Gone => {}
                Compared::Unchanged => measured.push(compared),
                Compared::Measured(measure, etag) => {
                    self.record(run, claim, &compared, measure, etag).await?;
                    measured.push(compared);
                }
            }
        }
        if whole {
            let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
            work.forget_forge_comparisons_except(run.project, &self.tracked.repo, &measured)
                .await?;
            work.commit_quietly().await?;
        }
        Ok(())
    }
}
