//! Where a project's writes to the outside tracker stand, and an admin's say over the ones that
//! need a person: trying a blocked or failed one again, or dropping one.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::ActionId;
use yw_domain::item::ExternalRef;
use yw_domain::tracker::{Action, ActionState, PassStop, TrackerPass};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, TrackerRefused};
use crate::named::Names;
use crate::ports::{Clock, Store, StoreError};
use crate::work::Work;

/// Why an admin's cancel leaves an action.
const CANCELLED_BY_ADMIN: &str = "cancelled by an admin";

/// When a scheduled pass over the project last ended, and how it stopped when it stopped before
/// its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassEnded {
    /// The pass.
    pub pass: TrackerPass,
    /// When it last ended; `None` before it first did.
    pub at: Option<OffsetDateTime>,
    /// How its last run stopped before its end; `None` when it ran to its end.
    pub stopped: Option<PassStop>,
}

/// An action, with whom and what it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionLine {
    /// The action.
    pub action: Action,
    /// The handle of its author, when a member's change filed it.
    pub author: Option<Handle>,
    /// Its item's reference, when it has one.
    pub item_ref: Option<ExternalRef>,
}

/// The line of `action`, read in `work`.
async fn line_of(work: &mut Work, names: &Names, action: Action) -> Result<ActionLine, AppError> {
    let project = work.project_id();
    let item_ref = work
        .item_state(project, action.item)
        .await?
        .and_then(|item| item.external_ref);
    let author = action
        .author
        .map(|member| names.handle(member))
        .transpose()?;
    Ok(ActionLine {
        action,
        author,
        item_ref,
    })
}

/// Where a project's writes to the tracker stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackerStatusReport {
    /// How many actions are in each state; a state no action is in is left out.
    pub counts: Vec<(ActionState, u64)>,
    /// The members whose token the tracker asked yw to slow down for, each with when the pause
    /// ends.
    pub paused: Vec<(Handle, OffsetDateTime)>,
    /// When each scheduled pass last ended.
    pub passes: Vec<PassEnded>,
    /// The blocked and failed actions, in the order filed.
    pub needs_attention: Vec<ActionLine>,
}

/// Shows any member of a project with a tracker where its writes stand.
pub struct TrackerStatus {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl TrackerStatus {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// The project's report.
    ///
    /// # Errors
    /// [`TrackerRefused::Off`] when the project names no tracker; [`AppError::Store`] when the
    /// store fails.
    pub async fn execute(&self, actor: &Actor) -> Result<TrackerStatusReport, AppError> {
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        tracked(&mut work, &self.hot_rules).await?;
        let names = Names::load(&mut work).await?;
        let counts = work.tracker_action_counts(project).await?;
        let mut paused = Vec::new();
        for allowance in work.tracker_allowances(project).await? {
            if let Some(until) = allowance.paused_at(now) {
                paused.push((names.handle(allowance.member)?, until));
            }
        }
        let mut passes = Vec::new();
        for pass in TrackerPass::ALL {
            let record = work.tracker_pass(project, pass).await?;
            passes.push(PassEnded {
                pass,
                at: record.as_ref().and_then(|record| record.last_ended_at),
                stopped: record.and_then(|record| record.stopped),
            });
        }
        let mut needs_attention = Vec::new();
        for action in work
            .tracker_actions_in(project, &[ActionState::Blocked, ActionState::Failed])
            .await?
        {
            needs_attention.push(line_of(&mut work, &names, action).await?);
        }
        Ok(TrackerStatusReport {
            counts,
            paused,
            passes,
            needs_attention,
        })
    }
}

/// Lets an admin try a blocked or failed action again, with every attempt back. One blocked
/// because its author left the project is written with the admin's own token from then on.
pub struct RetryTrackerAction {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl RetryTrackerAction {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// Queues `action` again, and answers its line.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless the actor is an admin; [`TrackerRefused::Off`] when the
    /// project names no tracker; [`AppError::NotFound`] for an action the project does not have;
    /// [`TrackerRefused::NotRetryable`] unless it is blocked or failed; [`AppError::Store`] when
    /// the store fails.
    pub async fn execute(&self, actor: &Actor, action: ActionId) -> Result<ActionLine, AppError> {
        actor.require_admin()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        tracked(&mut work, &self.hot_rules).await?;
        let stored = existing_action(&mut work, action).await?;
        let mut retried = stored.clone();
        let taken_over =
            retried
                .retry(now, actor.member)
                .map_err(|refused| TrackerRefused::NotRetryable {
                    action,
                    state: refused.from,
                })?;
        store(&mut work, &retried, &stored).await?;
        let names = Names::load(&mut work).await?;
        let line = line_of(&mut work, &names, retried).await?;
        work.commit_quietly().await?;
        tracing::info!(
            action = %action,
            by = %actor.member,
            taken_over,
            "an admin queued a tracker action again"
        );
        Ok(line)
    }
}

/// Lets an admin drop an action that waits, is blocked or failed, so it is never made.
pub struct CancelTrackerAction {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl CancelTrackerAction {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// Cancels `action`, and answers its line.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless the actor is an admin; [`TrackerRefused::Off`] when the
    /// project names no tracker; [`AppError::NotFound`] for an action the project does not have;
    /// [`TrackerRefused::NotCancellable`] unless it is queued, waits for a token, is blocked or
    /// failed; [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor, action: ActionId) -> Result<ActionLine, AppError> {
        actor.require_admin()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        tracked(&mut work, &self.hot_rules).await?;
        let stored = existing_action(&mut work, action).await?;
        let mut cancelled = stored.clone();
        cancelled
            .cancel(now, CANCELLED_BY_ADMIN)
            .map_err(|refused| TrackerRefused::NotCancellable {
                action,
                state: refused.from,
            })?;
        store(&mut work, &cancelled, &stored).await?;
        let names = Names::load(&mut work).await?;
        let line = line_of(&mut work, &names, cancelled).await?;
        work.commit_quietly().await?;
        Ok(line)
    }
}

/// Refuses a project that names no tracker.
async fn tracked(work: &mut Work, hot_rules: &HotRuleRegistry) -> Result<(), AppError> {
    let settings = work.project_settings(hot_rules).await?;
    if settings.tracker().is_none() {
        return Err(TrackerRefused::Off.into());
    }
    Ok(())
}

/// The project's action of this id.
async fn existing_action(work: &mut Work, action: ActionId) -> Result<Action, AppError> {
    let project = work.project_id();
    work.tracker_action(project, action)
        .await?
        .ok_or(AppError::NotFound(Missing::Action(action)))
}

/// Stores `moved`, read as `read`, in the transaction that holds the write lock.
async fn store(work: &mut Work, moved: &Action, read: &Action) -> Result<(), AppError> {
    let project = work.project_id();
    if work
        .update_tracker_action(project, moved, read.version)
        .await?
    {
        Ok(())
    } else {
        Err(AppError::Store(StoreError::Corrupt {
            what: format!("tracker action {} changed while it was read", read.id),
        }))
    }
}
