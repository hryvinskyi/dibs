//! The pull requests of one repository read alone: each one a claim in review waits for, and
//! each open one a member opened, sent with the version tag of the last answer. One whose end is
//! recorded already is sent without it: only a claim that recorded the pull request since waits for
//! it, and the tracker would answer that nothing changed.

use std::collections::BTreeSet;

use async_trait::async_trait;

use yw_domain::tracker::{IssueNumber, TrackerRepo};

use super::Forge;
use super::record::{ReadAlone, Seen};
use crate::error::AppError;
use crate::ports::{Conditional, IssueAt};
use crate::use_cases::reader_pass::logins::Logins;
use crate::use_cases::reader_pass::{PassRun, PassStep, StepResult};

/// Reads one repository's pull requests that yw waits on.
pub(super) struct ReviewsStep<'a> {
    forge: &'a Forge,
    repo: TrackerRepo,
}

impl<'a> ReviewsStep<'a> {
    pub(super) const fn new(forge: &'a Forge, repo: TrackerRepo) -> Self {
        Self { forge, repo }
    }

    /// The numbers of the pull requests of the repository a claim in review waits for, or that
    /// are open and were opened by a member, by their tracker login.
    async fn waited_on(&self, run: &PassRun<'_>) -> Result<BTreeSet<IssueNumber>, AppError> {
        let mut read = self.forge.store.read().await?;
        let mut numbers = BTreeSet::new();
        for claim in read.claims(run.project).await? {
            let Some(review) = claim.state.review() else {
                continue;
            };
            for pr in review.prs() {
                let ours = TrackerRepo::parse(pr.repo_path()).is_ok_and(|repo| repo == self.repo);
                if let (true, Ok(number)) = (ours, IssueNumber::new(pr.number())) {
                    numbers.insert(number);
                }
            }
        }
        let logins = Logins::of(&read.members(run.project).await?);
        for seen in read.open_forge_pulls(run.project, &self.repo).await? {
            if seen
                .pull
                .author
                .as_ref()
                .is_some_and(|author| logins.member(author).is_some())
            {
                numbers.insert(seen.pull.number);
            }
        }
        Ok(numbers)
    }
}

#[async_trait]
impl PassStep for ReviewsStep<'_> {
    fn name(&self) -> String {
        format!("reviews {}", self.repo)
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let forge = self.forge;
        for number in self.waited_on(run).await? {
            let etag = {
                let mut read = forge.store.read().await?;
                read.forge_pull(run.project, &self.repo, number)
                    .await?
                    .filter(|seen| seen.reported.is_none())
                    .and_then(|seen| seen.etag)
            };
            let at = IssueAt {
                repo: self.repo.clone(),
                number,
            };
            let read = forge
                .reads
                .pull_request(&run.token, &at, etag.as_ref())
                .await?;
            run.spent(read.allowance);
            let Conditional::Changed { value, etag } = read.value else {
                continue;
            };
            let seen = Seen {
                pull: &value.pull,
                alone: Some(ReadAlone {
                    etag,
                    mergeable: value.mergeable,
                }),
                listing: None,
            };
            forge.record(run, seen).await?;
        }
        Ok(())
    }
}
