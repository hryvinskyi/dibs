//! The commit status the server decides, written on the head of each open pull request of one
//! repository that a member opened, and the statuses it no longer stands behind taken back.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;

use yw_domain::commit::CommitSha;
use yw_domain::settings::TrackedRepo;
use yw_domain::tracker::{
    CommitStatus, LEDGER_WINDOW, status_room, status_to_write, withdrawal_of,
};

use super::Forge;
use super::record::answered;
use crate::error::AppError;
use crate::ports::{SeenPull, TrackerError, WrittenStatus};
use crate::use_cases::reader_pass::logins::Logins;
use crate::use_cases::reader_pass::{PassRun, PassStep, StepFault, StepResult};
use crate::use_cases::review::ReadPrStatus;
use crate::use_cases::slots::Scene;
use crate::work::Work;

/// What a write that landed changes in what is kept.
enum Landed {
    /// The status is the one now standing under its context.
    Keep(CommitStatus),
    /// The status under this context is taken back and no longer kept.
    Forget(CommitStatus),
}

/// How a write went.
enum Sent {
    /// The tracker filed it.
    Written,
    /// It was not filed; the next pass tries again.
    NotWritten,
    /// No more is written this pass: it or the reader's hour has no room for another write, or
    /// the reader no longer stores the token it runs under.
    Over,
}

/// Writes one repository's commit statuses.
pub(super) struct StatusesStep<'a> {
    forge: &'a Forge,
    tracked: TrackedRepo,
    /// The statuses this pass wrote, over every repository.
    written: Arc<AtomicUsize>,
}

impl<'a> StatusesStep<'a> {
    pub(super) const fn new(
        forge: &'a Forge,
        tracked: TrackedRepo,
        written: Arc<AtomicUsize>,
    ) -> Self {
        Self {
            forge,
            tracked,
            written,
        }
    }

    /// Each open pull request of the repository, with the status the server wants on its head:
    /// `None` for one no member opened, and wherever the repository wants none or does not know
    /// the base branch. The server is asked once for each base.
    async fn wanted(
        &self,
        run: &PassRun<'_>,
    ) -> Result<Vec<(SeenPull, Option<CommitStatus>)>, AppError> {
        let forge = self.forge;
        let now = forge.clock.now();
        let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
        let logins = Logins::of(&work.members(run.project).await?);
        let pulls = work
            .open_forge_pulls(run.project, &self.tracked.repo)
            .await?;
        let mut scene = Scene::load(&mut work, &forge.hot_rules, now).await?;
        scene.save(&mut work, &*forge.ids, now).await?;
        let mut answers: BTreeMap<String, Option<CommitStatus>> = BTreeMap::new();
        let mut wanted = Vec::new();
        for seen in pulls {
            let by_member = seen
                .pull
                .author
                .as_ref()
                .is_some_and(|author| logins.member(author).is_some());
            let status = if by_member {
                let base = &seen.pull.base_ref;
                if let Some(answer) = answers.get(base) {
                    answer.clone()
                } else {
                    let answer =
                        match ReadPrStatus::view(&mut work, &scene, self.tracked.id.as_str(), base)
                            .await
                        {
                            Ok(view) => view.enabled.then_some(CommitStatus {
                                state: view.state,
                                description: view.description,
                                context: view.context,
                            }),
                            Err(AppError::NotFound(_)) => None,
                            Err(error) => return Err(error),
                        };
                    answers.insert(base.clone(), answer.clone());
                    answer
                }
            } else {
                None
            };
            wanted.push((seen, status));
        }
        work.commit(&*forge.notifier).await?;
        Ok(wanted)
    }

    /// Writes `status` on `sha` when the pass and the reader's hour have room and the reader still
    /// stores the token, and keeps what `landed` says with the write in the ledger, in one unit. A
    /// write whose answer did not come may have landed, so it is counted, and nothing else is kept.
    async fn send(
        &self,
        run: &mut PassRun<'_>,
        sha: &CommitSha,
        status: &CommitStatus,
        landed: Landed,
    ) -> Result<Sent, StepFault> {
        let forge = self.forge;
        let now = forge.clock.now();
        let in_the_hour = {
            let mut read = forge.store.read().await?;
            read.tracker_writes_since(run.project, run.reader.id, now - LEDGER_WINDOW)
                .await?
        };
        if !status_room(self.written.load(Ordering::Relaxed), in_the_hour) {
            return Ok(Sent::Over);
        }
        if !run.token_still_usable(&*forge.credentials).await? {
            return Ok(Sent::Over);
        }
        let repo = &self.tracked.repo;
        let result = forge
            .reads
            .write_status(&run.token, repo, sha, status)
            .await;
        let timed_out = matches!(result, Err(TrackerError::TimedOut));
        let what = || format!("status {repo}@{sha} {}", status.context);
        let written = answered(run, what, result)?.is_some();
        if !written && !timed_out {
            return Ok(Sent::NotWritten);
        }
        self.written.fetch_add(1, Ordering::Relaxed);
        let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
        work.record_tracker_write(run.project, run.reader.id, now)
            .await?;
        if written {
            match landed {
                Landed::Keep(status) => {
                    let kept = WrittenStatus {
                        repo: repo.clone(),
                        sha: sha.clone(),
                        status,
                        written_at: now,
                    };
                    work.put_forge_status(run.project, &kept).await?;
                }
                Landed::Forget(status) => {
                    work.forget_forge_status(run.project, repo, sha, &status.context)
                        .await?;
                }
            }
        }
        work.commit_quietly().await?;
        Ok(if written {
            Sent::Written
        } else {
            Sent::NotWritten
        })
    }
}

#[async_trait]
impl PassStep for StatusesStep<'_> {
    fn name(&self) -> String {
        format!("statuses {}", self.tracked.repo)
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let forge = self.forge;
        let repo = &self.tracked.repo;
        for (seen, wanted) in self.wanted(run).await? {
            let sha = &seen.pull.head_sha;
            let standing = {
                let mut read = forge.store.read().await?;
                read.forge_statuses_on(run.project, repo, sha).await?
            };
            for last in &standing {
                if wanted
                    .as_ref()
                    .is_some_and(|wanted| wanted.context == last.context)
                {
                    continue;
                }
                let Some(withdrawal) = withdrawal_of(last) else {
                    let mut work = Work::begin_unattended(&*forge.store, run.project).await?;
                    work.forget_forge_status(run.project, repo, sha, &last.context)
                        .await?;
                    work.commit_quietly().await?;
                    continue;
                };
                let landed = Landed::Forget(last.clone());
                if let Sent::Over = self.send(run, sha, &withdrawal, landed).await? {
                    return Ok(());
                }
            }
            let Some(wanted) = wanted else {
                continue;
            };
            let last = standing.iter().find(|last| last.context == wanted.context);
            if status_to_write(last, &wanted) {
                let landed = Landed::Keep(wanted.clone());
                if let Sent::Over = self.send(run, sha, &wanted, landed).await? {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}
