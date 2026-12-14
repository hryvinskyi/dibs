//! The frame of a pass that reads the outside tracker on a schedule, under the token of the
//! project's reader: the hold on the project, the reader's token, what is left of its allowance,
//! the order of the pass's steps and how a pass that stopped early says so.
//!
//! A pass holds its project for itself, so no two runs of it overlap; a hold left by a run that
//! stopped runs out and the next run takes it. It reads under the reader's token and no other.
//! With no token yw can use for the reader the pass stops before it calls the tracker, and the
//! reader and every admin are told once: no message follows while the outage lasts, and the next
//! outage, after a pass that read again, is told again. The reader's allowance is shared with
//! every other pass that reads under that token: before each step the pass looks at what the
//! tracker last said was left, and stops when it is too little, saying which step the next pass
//! starts from; a step once begun reads to its end. Steps run in a fixed order, a pass starting
//! where the last one stopped and going once round.
//!
//! What a step reads it reads before it opens the transaction that stores what it found, and
//! each step stores its own findings: a pass that stops keeps everything its finished steps did.

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::member::Role;
use yw_domain::message::{Author, Importance, Recipients};
use yw_domain::settings::{ProjectSettings, TrackerSettings};
use yw_domain::tracker::{
    PASS_HOLD, PassStop, StopReason, TokenAllowance, TrackerPass, resume_order,
};

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{
    Allowance, Clock, EventNotifier, IdGen, Store, TrackerCredentials, TrackerError,
};
use crate::publishing::from_credentials;
use crate::records::MemberRecord;
use crate::tracker_token::TrackerToken;
use crate::use_cases::writing::{Posted, SystemPost, system_body};
use crate::work::Work;

/// What stops a step: the tracker's answer, or a fault of yw's own.
#[derive(Debug)]
pub(crate) enum StepFault {
    /// The tracker did not answer the read.
    Tracker(TrackerError),
    /// The store or a rule refused what the step found.
    App(AppError),
}

impl From<TrackerError> for StepFault {
    fn from(error: TrackerError) -> Self {
        Self::Tracker(error)
    }
}

impl From<AppError> for StepFault {
    fn from(error: AppError) -> Self {
        Self::App(error)
    }
}

impl From<crate::ports::StoreError> for StepFault {
    fn from(error: crate::ports::StoreError) -> Self {
        Self::App(AppError::Store(error))
    }
}

/// What a step may return.
pub(crate) type StepResult = Result<(), StepFault>;

/// One step of a pass: a read of one thing from the tracker and the transactions that store what
/// it found.
#[async_trait]
pub(crate) trait PassStep: Send + Sync {
    /// The name the step is stored and shown under, such as `issues acme/widgets`.
    fn name(&self) -> String;

    /// Runs the step.
    async fn run(&self, run: &mut PassRun<'_>) -> StepResult;
}

/// A pass that reads the tracker under the reader's token: its name and its steps.
pub(crate) trait ReadingPass: Send + Sync {
    /// Which pass it is.
    fn pass(&self) -> TrackerPass;

    /// Its steps over a project whose tracker is `tracker`, in the order a pass takes them.
    fn steps(&self, tracker: &TrackerSettings) -> Vec<Box<dyn PassStep + '_>>;
}

/// What a step reads with: the project, its settings, the reader and their token, and what the
/// tracker said is left of the token's allowance.
pub(crate) struct PassRun<'a> {
    /// The project.
    pub(crate) project: ProjectId,
    /// Its settings.
    pub(crate) settings: &'a ProjectSettings,
    /// Its tracker's settings.
    pub(crate) tracker: &'a TrackerSettings,
    /// The member who reads the tracker for it.
    pub(crate) reader: &'a MemberRecord,
    /// Their token.
    pub(crate) token: &'a TrackerToken,
    /// When the pass started.
    pub(crate) started: OffsetDateTime,
    allowance: TokenAllowance,
}

impl PassRun<'_> {
    /// Keeps what an answer said is left of the token's allowance.
    pub(crate) fn spent(&mut self, allowance: Allowance) {
        self.allowance = self.allowance.answered(
            allowance.rest_remaining,
            allowance.graphql_remaining,
            allowance.reset_at,
        );
    }
}

/// How one run of a pass over a project ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PassEnd {
    /// The project names no tracker, or another run holds it.
    Skipped,
    /// It ran every step.
    Ran,
    /// It stopped before its end.
    Stopped(PassStop),
}

/// Runs reading passes over projects, as the module says.
pub(crate) struct ReaderPasses {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
    credentials: Arc<dyn TrackerCredentials>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
}

impl ReaderPasses {
    /// Builds the frame.
    pub(crate) fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
            credentials: deps.credentials(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// One run of `job` over `project`.
    ///
    /// # Errors
    /// [`AppError`] when the store fails, or a step's findings cannot be stored; the hold is let
    /// go all the same, and the next run starts from its first step.
    pub(crate) async fn run(
        &self,
        job: &dyn ReadingPass,
        project: ProjectId,
    ) -> Result<PassEnd, AppError> {
        let pass = job.pass();
        let now = self.clock.now();
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let Some(tracker) = settings.tracker().cloned() else {
            work.commit_quietly().await?;
            return Ok(PassEnd::Skipped);
        };
        if !work
            .take_tracker_lease(project, pass, now, now + PASS_HOLD)
            .await?
        {
            work.commit_quietly().await?;
            return Ok(PassEnd::Skipped);
        }
        let last_stop = work
            .tracker_pass(project, pass)
            .await?
            .and_then(|record| record.stopped);
        let reader = work
            .member_by_handle(project, tracker.reader())
            .await?
            .filter(MemberRecord::is_present);
        work.commit_quietly().await?;
        let resume_at = last_stop.as_ref().and_then(|stop| stop.resume_at.clone());
        let token = match &reader {
            Some(reader) => self
                .credentials
                .token_for(project, reader.id)
                .await
                .map_err(from_credentials)?,
            None => None,
        };
        let (Some(reader), Some(token)) = (reader, token) else {
            let stop = PassStop {
                reason: StopReason::NoReaderToken,
                at: now,
                resume_at,
            };
            self.end(project, pass, Some(&stop), None, &tracker).await?;
            return Ok(PassEnd::Stopped(stop));
        };
        let allowance = self.allowance(project, reader.id).await?;
        let mut run = PassRun {
            project,
            settings: &settings,
            tracker: &tracker,
            reader: &reader,
            token: &token,
            started: now,
            allowance,
        };
        let steps = job.steps(&tracker);
        let names: Vec<String> = steps.iter().map(|step| step.name()).collect();
        let mut outcome = Ok(None);
        for name in resume_order(&names, resume_at.as_ref()) {
            let Some(step) = steps.iter().find(|step| step.name() == name) else {
                continue;
            };
            if run.allowance.reading_low(self.clock.now()) {
                outcome = Ok(Some(self.stop(StopReason::ReaderAllowance, &name)));
                break;
            }
            match step.run(&mut run).await {
                Ok(()) => {}
                Err(StepFault::App(error)) => {
                    outcome = Err((error, name));
                    break;
                }
                Err(StepFault::Tracker(error)) => {
                    outcome = Ok(self.tracker_fault(&mut run, error, &name).await?);
                    break;
                }
            }
        }
        let allowance = run.allowance;
        match outcome {
            Ok(stop) => {
                self.end(project, pass, stop.as_ref(), Some(&allowance), &tracker)
                    .await?;
                Ok(stop.map_or(PassEnd::Ran, PassEnd::Stopped))
            }
            Err((error, step)) => {
                tracing::warn!(error = ?error, step, "a tracker reading step failed");
                self.end(project, pass, None, Some(&allowance), &tracker)
                    .await?;
                Err(error)
            }
        }
    }

    /// What the tracker last said is left of the reader's token's allowance.
    async fn allowance(
        &self,
        project: ProjectId,
        reader: MemberId,
    ) -> Result<TokenAllowance, AppError> {
        let mut read = self.store.read().await?;
        Ok(read
            .tracker_allowance(project, reader)
            .await?
            .unwrap_or_else(|| TokenAllowance::fresh(reader)))
    }

    /// The stop of a pass for `reason`, the next pass starting from `step`.
    fn stop(&self, reason: StopReason, step: &str) -> PassStop {
        PassStop {
            reason,
            at: self.clock.now(),
            resume_at: Some(step.to_owned()),
        }
    }

    /// What follows when the tracker did not answer a read of `step`: a refused token stops the
    /// pass as having none, and is marked so; a limit pauses the token and stops the pass as out
    /// of allowance; any other answer is logged, and the next pass starts from the step again.
    async fn tracker_fault(
        &self,
        run: &mut PassRun<'_>,
        error: TrackerError,
        step: &str,
    ) -> Result<Option<PassStop>, AppError> {
        let now = self.clock.now();
        match error {
            TrackerError::TokenRefused(reason) => {
                self.credentials
                    .mark_refused(run.project, run.reader.id, now, reason)
                    .await
                    .map_err(from_credentials)?;
                Ok(Some(self.stop(StopReason::NoReaderToken, step)))
            }
            TrackerError::RateLimited {
                retry_after,
                secondary,
            } => {
                run.allowance = run.allowance.paused(now, retry_after, secondary);
                Ok(Some(self.stop(StopReason::ReaderAllowance, step)))
            }
            other => {
                tracing::warn!(error = %other, step, "the tracker did not answer a reading step");
                Ok(None)
            }
        }
    }

    /// Ends the run: lets the hold go, keeps how it stopped and what is left of the allowance,
    /// and tells the reader and the admins when this run starts an outage of the reader's token.
    async fn end(
        &self,
        project: ProjectId,
        pass: TrackerPass,
        stopped: Option<&PassStop>,
        allowance: Option<&TokenAllowance>,
        tracker: &TrackerSettings,
    ) -> Result<(), AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let outage = stopped.is_some_and(|stop| stop.reason == StopReason::NoReaderToken);
        let mut told = false;
        for known in TrackerPass::ALL {
            let in_outage = work
                .tracker_pass(project, known)
                .await?
                .and_then(|record| record.stopped)
                .is_some_and(|stop| stop.reason == StopReason::NoReaderToken);
            told |= in_outage;
        }
        work.end_tracker_pass(project, pass, now, stopped).await?;
        if let Some(allowance) = allowance {
            work.put_tracker_allowance(project, allowance).await?;
        }
        if outage && !told {
            self.tell_outage(&mut work, project, tracker, now).await?;
        }
        work.commit(&*self.notifier).await
    }

    /// Tells the reader and every admin that the reader has no token yw can use.
    async fn tell_outage(
        &self,
        work: &mut Work,
        project: ProjectId,
        tracker: &TrackerSettings,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        let members = work.members(project).await?;
        let reader = tracker.reader();
        let to: BTreeSet<MemberId> = members
            .iter()
            .filter(|member| member.is_present())
            .filter(|member| member.role == Role::Admin || member.handle == *reader)
            .map(|member| member.id)
            .collect();
        if to.is_empty() {
            return Ok(());
        }
        let lead = format!(
            "yw stopped reading GitHub for this project: its tracker reader, {reader}, has no GitHub token yw can use. Until {reader} stores one with yw tracker token set, nothing that changes on GitHub reaches yw. An admin can also name another reader in the project's tracker settings."
        );
        SystemPost {
            ids: Posted::next(&*self.ids),
            subject: "The tracker's reader has no usable token".to_owned(),
            item: None,
            on_behalf_of: Author::System,
            to: Recipients::Members(to),
            body: system_body(&lead, None)?,
            importance: Importance::High,
            ack_required: false,
        }
        .send(work, now)
        .await?;
        Ok(())
    }
}
