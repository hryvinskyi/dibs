//! The listing of one repository's pull requests changed since the last listing, each handled
//! oldest first in a unit that also moves the listing's place.

use async_trait::async_trait;

use yw_domain::tracker::{TrackerRepo, in_listing_window, listing_floor};

use super::record::Seen;
use super::{Forge, listing_source};
use crate::ports::{Conditional, ForgePull, ListedState};
use crate::use_cases::reader_pass::cursor::{self, Cursor};
use crate::use_cases::reader_pass::{PassRun, PassStep, StepResult};
use crate::work::Work;

/// Lists one repository's pull requests.
pub(super) struct PullsStep<'a> {
    forge: &'a Forge,
    repo: TrackerRepo,
}

impl<'a> PullsStep<'a> {
    pub(super) const fn new(forge: &'a Forge, repo: TrackerRepo) -> Self {
        Self { forge, repo }
    }
}

#[async_trait]
impl PassStep for PullsStep<'_> {
    fn name(&self) -> String {
        listing_source(&self.repo)
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let name = self.name();
        let forge = self.forge;
        let last = cursor::load(&*forge.store, run.project, &name).await?;
        let (state, floor) = match &last {
            Some(last) => (ListedState::All, Some(listing_floor(last.since))),
            None => (ListedState::Open, None),
        };
        let read = forge
            .reads
            .pull_requests(
                &run.token,
                &self.repo,
                state,
                floor,
                last.as_ref().and_then(|last| last.etag.as_ref()),
            )
            .await?;
        run.spent(read.allowance);
        let Conditional::Changed { value, etag } = read.value else {
            return Ok(());
        };
        let start = last.as_ref().map_or(run.started, |last| last.since);
        let mut oldest_first: Vec<&ForgePull> = value
            .iter()
            .filter(|pull| {
                last.as_ref()
                    .is_none_or(|last| in_listing_window(last.since, pull.updated_at))
            })
            .collect();
        oldest_first.sort_by_key(|pull| (pull.updated_at, pull.number));
        let mut since = start;
        for pull in oldest_first {
            since = since.max(pull.updated_at);
            let place = Cursor { since, etag: None };
            let seen = Seen {
                pull,
                alone: None,
                listing: Some((&name, place)),
            };
            forge.record(run, seen).await?;
        }
        let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
        cursor::keep(&mut work, &name, &Cursor { since, etag }, forge.clock.now()).await?;
        work.commit_quietly().await?;
        Ok(())
    }
}
