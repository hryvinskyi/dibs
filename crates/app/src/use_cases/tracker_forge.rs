//! The forge: the pull requests of the tracker's repositories reaching yw, one pass over each
//! project that names a tracker, as the service runs it on a schedule.
//!
//! For each repository the pass first lists the pull requests changed since the last listing,
//! the most recently changed first and back to ten minutes before where the last one left off, so
//! nothing changed while it read is missed; the very first listing reads only the open ones. Each
//! one listed is handled oldest first, in a unit of its own that also moves the listing's place,
//! so a pass that stops keeps what it handled. Then it reads, alone and with the version tag of
//! the last answer, each pull request a claim in review waits for and each open one a member
//! opened.
//!
//! A merge or a close yw has not recorded is recorded as an outside forge's report records it:
//! once, however many passes see it, and however long ago it happened; a merge carries the files
//! it changed, read first, and names its branch only when the branch lives in the pull request's
//! own repository. Whether an open pull request merges cleanly is recorded when it changed; an
//! answer GitHub is still working out is read again at the next pass. Every read is made under
//! the reader's token, within what is left of its allowance, before the unit that stores it.
//!
//! While a project's tracker reads its pull requests, the routes an outside forge reports them
//! through refuse its reports, so nothing is heard twice.

mod pulls;
mod record;
mod reviews;

use std::sync::Arc;

use yw_domain::settings::{ProjectSettings, TrackerSettings};
use yw_domain::tracker::{TrackerPass, TrackerRepo};

use self::pulls::PullsStep;
use self::reviews::ReviewsStep;
use crate::dependencies::Dependencies;
use crate::error::{AppError, TrackerRefused};
use crate::ports::{Clock, EventNotifier, Store, TrackerForge};
use crate::use_cases::reader_pass::{PassStep, PassesReport, ReaderPasses, ReadingPass};
use crate::use_cases::report_pr_state::ReportPrState;
use crate::use_cases::review::ReportPr;

/// Refuses an outside forge's report to a project whose tracker reads its pull requests itself.
///
/// # Errors
/// [`TrackerRefused::OwnsForge`] when `settings` name a tracker.
pub(crate) fn outside_forge_refused(settings: &ProjectSettings) -> Result<(), AppError> {
    if settings.tracker().is_some() {
        return Err(TrackerRefused::OwnsForge.into());
    }
    Ok(())
}

/// The name the place of the listing of `repo`'s pull requests is kept under.
pub(crate) fn listing_source(repo: &TrackerRepo) -> String {
    format!("pulls {repo}")
}

/// What every step of the forge works with.
pub(crate) struct Forge {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
    reads: Arc<dyn TrackerForge>,
    merges: ReportPr,
    states: ReportPrState,
}

impl ReadingPass for Forge {
    fn pass(&self) -> TrackerPass {
        TrackerPass::Forge
    }

    fn steps(&self, tracker: &TrackerSettings) -> Vec<Box<dyn PassStep + '_>> {
        let mut steps: Vec<Box<dyn PassStep + '_>> = Vec::new();
        for tracked in tracker.repos() {
            steps.push(Box::new(PullsStep::new(self, tracked.repo.clone())));
            steps.push(Box::new(ReviewsStep::new(self, tracked.repo.clone())));
        }
        steps
    }
}

/// Brings the pull requests of the tracker's repositories into yw, as the module says.
pub struct TrackerForgePass {
    passes: ReaderPasses,
    forge: Option<Forge>,
}

impl TrackerForgePass {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            passes: ReaderPasses::new(deps),
            forge: deps.tracker_forge.clone().map(|reads| Forge {
                store: deps.store.clone(),
                clock: deps.clock.clone(),
                notifier: deps.notifier.clone(),
                reads,
                merges: ReportPr::new(deps),
                states: ReportPrState::new(deps),
            }),
        }
    }

    /// Reads every project that names a tracker once. A server that cannot read the tracker
    /// reads none.
    ///
    /// # Errors
    /// [`AppError::Store`] when the projects cannot be listed; a project the pass fails in is in
    /// the report instead.
    pub async fn execute(&self) -> Result<PassesReport, AppError> {
        match &self.forge {
            Some(forge) => self.passes.run_all(forge).await,
            None => Ok(PassesReport::default()),
        }
    }
}
