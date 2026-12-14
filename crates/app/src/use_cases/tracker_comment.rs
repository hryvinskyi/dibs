//! A member filing a comment on an issue or pull request of the tracker under a key of their
//! choosing, for the worker to post under their own token.
//!
//! The comment stands for no item: it names its repository, which must be one the tracker
//! settings list, and its number. A key names one comment of the project: the same member filing
//! it again on the same issue or pull request is answered the comment filed first, whatever the
//! text, so a filing whose answer was lost may be sent again; any other filing under a key taken
//! is refused, never answered as if its comment were filed. The
//! posted text ends with a marker naming the key, by which a retry finds a comment an earlier
//! attempt posted, so the issue or pull request shows it once.

use std::sync::Arc;

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::tracker::{
    ActionOn, ActionPayload, ActionTarget, Comment, CommentBody, CommentKey, CommentMarker,
    IssueNumber, NewAction, TrackerRepo,
};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, TrackerRefused};
use crate::named::Names;
use crate::outbox::{self, Enqueued};
use crate::ports::{Clock, Store, StoreError};
use crate::use_cases::tracker_actions::{ActionLine, line_of};
use crate::work::Work;

/// What a member files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackerCommentInput {
    /// The repository of the issue or pull request.
    pub repo: TrackerRepo,
    /// Its number.
    pub number: IssueNumber,
    /// The key the comment is filed under.
    pub key: CommentKey,
    /// What it says.
    pub body: CommentBody,
}

/// The comment filed under the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiledComment {
    /// Its action.
    pub line: ActionLine,
    /// Whether this filing made it; `false` when the key named a comment filed before.
    pub created: bool,
}

/// Files a member's comment, as the module says.
pub struct FileTrackerComment {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl FileTrackerComment {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// Files the comment, or answers the one the same member filed under its key before on the
    /// same issue or pull request.
    ///
    /// # Errors
    /// [`TrackerRefused::Off`] when the project names no tracker; [`TrackerRefused::UnknownRepo`]
    /// for a repository the tracker settings do not list; [`TrackerRefused::KeyTaken`] when the
    /// key names a comment of another member or on another issue or pull request;
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: TrackerCommentInput,
    ) -> Result<FiledComment, AppError> {
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let tracker = settings.tracker().ok_or(TrackerRefused::Off)?;
        if !tracker
            .repos()
            .iter()
            .any(|tracked| tracked.repo == input.repo)
        {
            return Err(TrackerRefused::UnknownRepo { repo: input.repo }.into());
        }
        let target = ActionOn::Target(ActionTarget {
            repo: input.repo,
            number: input.number,
        });
        if let Some(filed) = work.tracker_action_by_key(project, &input.key).await? {
            return self
                .answer_same(work, actor, &target, &input.key, filed)
                .await;
        }
        let action = NewAction {
            on: target.clone(),
            key: Some(input.key.clone()),
            author: Some(actor.member),
            payload: ActionPayload::Comment(Comment {
                marker: CommentMarker::keyed(&input.key),
                body: input.body,
            }),
            login: None,
            held: false,
            at: self.clock.now(),
        };
        let id = match outbox::enqueue(&mut *work, project, &action).await {
            Ok(Enqueued::Inserted(id) | Enqueued::Merged(id)) => id,
            Err(AppError::Store(StoreError::Duplicate)) => {
                drop(work);
                return self.again(actor, &target, &input.key).await;
            }
            Err(error) => return Err(error),
        };
        let filed = work.tracker_action(project, id).await?.ok_or_else(|| {
            AppError::Store(StoreError::Corrupt {
                what: format!("tracker action {id} was filed and is gone"),
            })
        })?;
        self.answer(work, filed, true).await
    }

    /// Answers the comment another filing under `key` made while this one filed, when it is the
    /// same filing.
    async fn again(
        &self,
        actor: &Actor,
        target: &ActionOn,
        key: &CommentKey,
    ) -> Result<FiledComment, AppError> {
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let filed = work
            .tracker_action_by_key(actor.project, key)
            .await?
            .ok_or_else(|| {
                AppError::Store(StoreError::Corrupt {
                    what: format!("the tracker action filed under {key} is gone"),
                })
            })?;
        self.answer_same(work, actor, target, key, filed).await
    }

    /// Answers `filed`, the comment filed under `key` before, when the caller filed it on
    /// `target`; refuses any other filing under the key.
    async fn answer_same(
        &self,
        work: Work,
        actor: &Actor,
        target: &ActionOn,
        key: &CommentKey,
        filed: yw_domain::tracker::Action,
    ) -> Result<FiledComment, AppError> {
        if filed.author != Some(actor.member) || filed.on != *target {
            return Err(TrackerRefused::KeyTaken { key: key.clone() }.into());
        }
        self.answer(work, filed, false).await
    }

    /// Commits `work` and answers `filed`.
    async fn answer(
        &self,
        mut work: Work,
        filed: yw_domain::tracker::Action,
        created: bool,
    ) -> Result<FiledComment, AppError> {
        let names = Names::load(&mut work).await?;
        let line = line_of(&mut work, &names, filed).await?;
        work.commit_quietly().await?;
        Ok(FiledComment { line, created })
    }
}
