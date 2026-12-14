//! The ingest: what changes on the outside tracker reaching yw, one pass over each project that
//! names a tracker, as the service runs it on a schedule.
//!
//! A pass reads, repository by repository, the issues and then the comments changed since the
//! last pass, a few minutes before it so nothing changed while it read is missed; then the
//! board's rows; then the merge commits of the pull requests yw heard were merged; then each
//! repository's deployments. Every read is made under the reader's token, within what is left of
//! its allowance, and sent with the version tag of the last answer where the tracker can answer
//! "unchanged".
//!
//! An issue yw does not know becomes an item, unless it is a pull request, closed, or carries
//! the marker of an item yw opened it for, which takes it as its issue instead. A known issue's
//! close completes its item's claim, and a reopened one may be claimed again. A comment on a
//! known issue becomes a note, unless yw wrote it. A board row yw never saw is taken as it
//! stands; a row someone moved out of the column yw wrote is put back, and whoever moved it is
//! told the board follows yw. A deployment lifts the holds it meets. The very first pass takes
//! every open issue and those closed in the last thirty days, and no comment written before it.

mod board;
mod comments;
mod cursor;
mod deploys;
mod issues;

use std::sync::Arc;

use yw_domain::ids::ProjectId;
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::settings::TrackerSettings;
use yw_domain::tracker::TrackerPass;

use self::board::BoardStep;
use self::comments::CommentsStep;
use self::deploys::{DeploymentsStep, PullsStep};
use self::issues::IssuesStep;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, IdGen, Store, TrackerIngest};
use crate::use_cases::reader_pass::{PassEnd, PassStep, ReaderPasses, ReadingPass};

/// What one pass over every project did.
#[derive(Debug, Default)]
pub struct IngestReport {
    /// How many projects that name a tracker were read.
    pub projects: usize,
    /// How many of them stopped before the end of their pass.
    pub stopped: usize,
    /// The projects the pass failed in, each with why; the others were read all the same.
    pub failed: Vec<(ProjectId, AppError)>,
}

/// What every step of the ingest works with.
pub(crate) struct Ingest {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    schemes: Arc<RefSchemeRegistry>,
    reads: Arc<dyn TrackerIngest>,
}

impl ReadingPass for Ingest {
    fn pass(&self) -> TrackerPass {
        TrackerPass::Ingest
    }

    fn steps(&self, tracker: &TrackerSettings) -> Vec<Box<dyn PassStep + '_>> {
        let mut steps: Vec<Box<dyn PassStep + '_>> = Vec::new();
        for tracked in tracker.repos() {
            steps.push(Box::new(IssuesStep::new(self, tracked.repo.clone())));
            steps.push(Box::new(CommentsStep::new(self, tracked.repo.clone())));
        }
        steps.push(Box::new(BoardStep::new(self)));
        steps.push(Box::new(PullsStep::new(self)));
        for tracked in tracker.repos() {
            steps.push(Box::new(DeploymentsStep::new(self, tracked.clone())));
        }
        steps
    }
}

/// Brings what changed on the tracker into yw, as the module says.
pub struct TrackerIngestPass {
    store: Arc<dyn Store>,
    passes: ReaderPasses,
    ingest: Option<Ingest>,
}

impl TrackerIngestPass {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            passes: ReaderPasses::new(deps),
            ingest: deps.tracker_ingest.clone().map(|reads| Ingest {
                store: deps.store.clone(),
                clock: deps.clock.clone(),
                ids: deps.ids.clone(),
                notifier: deps.notifier.clone(),
                schemes: deps.ref_schemes.clone(),
                reads,
            }),
        }
    }

    /// Reads every project that names a tracker once. A server that cannot read the tracker
    /// reads none.
    ///
    /// # Errors
    /// [`AppError::Store`] when the projects cannot be listed; a project the pass fails in is in
    /// the report instead.
    pub async fn execute(&self) -> Result<IngestReport, AppError> {
        let mut report = IngestReport::default();
        let Some(ingest) = &self.ingest else {
            return Ok(report);
        };
        let mut tx = self.store.read().await?;
        let projects = tx.project_ids().await?;
        drop(tx);
        for project in projects {
            match self.passes.run(ingest, project).await {
                Ok(PassEnd::Skipped) => {}
                Ok(PassEnd::Ran) => report.projects += 1,
                Ok(PassEnd::Stopped(_)) => {
                    report.projects += 1;
                    report.stopped += 1;
                }
                Err(error) => report.failed.push((project, error)),
            }
        }
        Ok(report)
    }
}
