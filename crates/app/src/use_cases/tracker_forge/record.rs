//! What a pull request read from the tracker becomes in yw: its end recorded once, as an outside
//! forge's report records it, with the files a merge changed read first; whether it merges
//! cleanly recorded when that changed; and the pull request kept as it was read, all in one unit.

use std::collections::BTreeSet;

use yw_domain::paths::RelPath;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::tracker::{PullEnd, end_to_report, kept_report, mergeability_to_tell, merged_head};

use super::Forge;
use crate::error::AppError;
use crate::ports::{Etag, ForgePull, IssueAt, Read, SeenPull, StoreError, TrackerError};
use crate::use_cases::reader_pass::cursor::{self, Cursor};
use crate::use_cases::reader_pass::{PassRun, StepFault, StepResult};
use crate::use_cases::report_pr_state::PrStateReport;
use crate::use_cases::review::{PrReport, ReportedEnd};
use crate::work::Work;

/// A pull request read alone: its version tag, and whether it merges cleanly.
pub(super) struct ReadAlone {
    /// The version tag of the answer.
    pub(super) etag: Option<Etag>,
    /// Whether it merges cleanly; `None` while the tracker is still working it out.
    pub(super) mergeable: Option<bool>,
}

/// One read of a pull request, to record.
pub(super) struct Seen<'a> {
    /// The pull request as read.
    pub(super) pull: &'a ForgePull,
    /// What reading it alone said, when it was read alone rather than listed.
    pub(super) alone: Option<ReadAlone>,
    /// The place of the listing that read it, to keep in the same unit, when a listing did.
    pub(super) listing: Option<(&'a str, Cursor)>,
}

impl Forge {
    /// Records what `seen` says, as the module says, in one unit after every read it needs.
    pub(super) async fn record(&self, run: &mut PassRun<'_>, seen: Seen<'_>) -> StepResult {
        let pull = seen.pull;
        let stored = {
            let mut read = self.store.read().await?;
            read.forge_pull(run.project, &pull.repo, pull.number)
                .await?
        };
        let reported = stored.as_ref().and_then(|stored| stored.reported);
        let told = stored.as_ref().and_then(|stored| stored.mergeable_told);
        let to_report = end_to_report(pull.end, reported);
        let files = match to_report {
            Some(PullEnd::Merged) => self.files(run, pull).await?,
            Some(PullEnd::Closed) | None => None,
        };
        let to_tell = match &seen.alone {
            Some(alone) if pull.end.is_none() => mergeability_to_tell(alone.mergeable, told),
            _ => None,
        };
        let pr = pr_of(pull)?;
        let mut work = Work::begin_unattended(&*self.store, run.project).await?;
        if let Some(end) = to_report {
            let report = PrReport {
                pr: pr.clone(),
                end: reported_end(pull, end, files),
            };
            self.merges.apply(&mut work, run.settings, report).await?;
        }
        if let Some(mergeable) = to_tell {
            let report = PrStateReport {
                pr,
                mergeable,
                head: own_branch(pull),
            };
            self.states
                .apply(&mut work, Some(run.settings), report)
                .await?;
        }
        let etag = match seen.alone {
            Some(alone) => alone.etag,
            None => stored.as_ref().and_then(|stored| stored.etag.clone()),
        };
        let kept = SeenPull {
            pull: pull.clone(),
            etag,
            reported: to_report.or_else(|| kept_report(pull.end, reported)),
            mergeable_told: to_tell.or(told),
        };
        work.put_forge_pull(run.project, &kept).await?;
        if let Some((source, place)) = &seen.listing {
            cursor::keep(&mut work, source, place, self.clock.now()).await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(())
    }

    /// The paths a merged pull request changed, read under the reader's token; `None`, and kept as
    /// a read not answered, when the tracker did not answer, so the merge is recorded without
    /// them.
    async fn files(
        &self,
        run: &mut PassRun<'_>,
        pull: &ForgePull,
    ) -> Result<Option<BTreeSet<RelPath>>, StepFault> {
        let at = IssueAt {
            repo: pull.repo.clone(),
            number: pull.number,
        };
        match self.reads.pull_files(&run.token, &at).await {
            Ok(read) => {
                run.spent(read.allowance);
                Ok(Some(
                    read.value
                        .iter()
                        .filter_map(|path| RelPath::parse(path).ok())
                        .collect(),
                ))
            }
            Err(error @ (TrackerError::TokenRefused(_) | TrackerError::RateLimited { .. })) => {
                Err(error.into())
            }
            Err(error) => {
                tracing::warn!(error = %error, pull = %pr_text(pull), "the files of a merged pull request could not be read");
                run.could_not_read(format!("files {}", pr_text(pull)));
                Ok(None)
            }
        }
    }
}

/// How a report names `end`, the end of `pull`.
fn reported_end(pull: &ForgePull, end: PullEnd, files: Option<BTreeSet<RelPath>>) -> ReportedEnd {
    match end {
        PullEnd::Merged => ReportedEnd::Merged {
            base: pull.base_ref.clone(),
            merged_at: pull.merged_at.unwrap_or(pull.updated_at),
            files,
            head: own_branch(pull),
        },
        PullEnd::Closed => ReportedEnd::Closed,
    }
}

/// The head branch of `pull`, when it lives in the pull request's own repository.
pub(super) fn own_branch(pull: &ForgePull) -> Option<BranchName> {
    merged_head(&pull.repo, pull.head_repo.as_ref(), &pull.head_ref)
        .and_then(|name| BranchName::parse(name).ok())
}

/// `owner/name#number`.
fn pr_text(pull: &ForgePull) -> String {
    format!("{}#{}", pull.repo, pull.number)
}

/// The pull request as a claim records it.
fn pr_of(pull: &ForgePull) -> Result<PrRef, AppError> {
    PrRef::parse(&pr_text(pull)).map_err(|_| {
        AppError::Store(StoreError::Corrupt {
            what: format!(
                "pull request {} is not written owner/name#number",
                pr_text(pull)
            ),
        })
    })
}

/// What the tracker answered a read or a write of one of the things a step goes through, kept as
/// spent: its value, or `None` when the tracker did not answer it, which is kept by name as `what`
/// and leaves only that one thing for the next pass. A refused token or a spent allowance stops
/// the step.
pub(super) fn answered<T>(
    run: &mut PassRun<'_>,
    what: impl FnOnce() -> String,
    result: Result<Read<T>, TrackerError>,
) -> Result<Option<T>, StepFault> {
    match result {
        Ok(read) => {
            run.spent(read.allowance);
            Ok(Some(read.value))
        }
        Err(error @ (TrackerError::TokenRefused(_) | TrackerError::RateLimited { .. })) => {
            Err(error.into())
        }
        Err(error) => {
            let what = what();
            tracing::warn!(error = %error, what, "the tracker did not answer a read of the forge");
            run.could_not_read(what);
            Ok(None)
        }
    }
}
