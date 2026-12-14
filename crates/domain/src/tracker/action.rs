//! A write waiting to be made in the outside tracker, the states it passes through, and the moves
//! between them that yw makes by itself; the worker that makes the writes moves it the rest of
//! the way.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::kinds::{CloseRules, CommentRules, CreateIssueRules, KindRules, SetFieldsRules};
use super::values::{CloseReason, CommentBody, CommentMarker, IssueBody, TrackerRepo};
use crate::ids::{ActionId, ItemId, MemberId};
use crate::item::Title;
use crate::member::ExternalLogin;

/// What blocks a member's unfinished actions once the member is removed from the project.
pub const MEMBER_REMOVED: &str = "member_removed";

/// Where an action stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActionState {
    /// Waiting for the worker.
    Queued,
    /// Taken by a member's own request, which makes the write itself while it waits.
    Held,
    /// Taken by the worker, which is making the write.
    Running,
    /// Made.
    Done,
    /// Given up after its attempts ran out.
    Failed,
    /// Never to be made: the tracker refused it for good, or it can no longer be made for whom it
    /// was filed.
    Blocked,
    /// Never to be made: a later action took its place.
    Cancelled,
    /// Waiting for its author to store a token the tracker takes.
    WaitingForToken,
    /// Its write may or may not have landed; the worker finds out before it writes again.
    Unknown,
}

impl ActionState {
    /// Every state.
    pub const ALL: [Self; 9] = [
        Self::Queued,
        Self::Held,
        Self::Running,
        Self::Done,
        Self::Failed,
        Self::Blocked,
        Self::Cancelled,
        Self::WaitingForToken,
        Self::Unknown,
    ];

    /// The name the state is stored by.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Held => "held",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
            Self::Cancelled => "cancelled",
            Self::WaitingForToken => "waiting_for_token",
            Self::Unknown => "unknown",
        }
    }

    /// The state stored by `key`, if any.
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.key() == key)
    }

    /// Whether nothing more happens to an action in this state.
    pub const fn is_finished(self) -> bool {
        matches!(
            self,
            Self::Done | Self::Failed | Self::Blocked | Self::Cancelled
        )
    }
}

/// The kinds of write yw makes in the tracker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActionKind {
    /// Opens an issue for an item.
    CreateIssue,
    /// Writes an item's row on the board: its column and its mapped fields.
    SetFields,
    /// Posts a comment on an item's issue.
    Comment,
    /// Closes an item's issue.
    Close,
}

impl ActionKind {
    /// Every kind.
    pub const ALL: [Self; 4] = [
        Self::CreateIssue,
        Self::SetFields,
        Self::Comment,
        Self::Close,
    ];

    /// The name the kind is stored by.
    pub const fn key(self) -> &'static str {
        match self {
            Self::CreateIssue => "create_issue",
            Self::SetFields => "set_fields",
            Self::Comment => "comment",
            Self::Close => "close",
        }
    }

    /// The kind stored by `key`, if any.
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }

    /// The rules actions of this kind follow.
    pub fn rules(self) -> &'static dyn KindRules {
        match self {
            Self::CreateIssue => &CreateIssueRules,
            Self::SetFields => &SetFieldsRules,
            Self::Comment => &CommentRules,
            Self::Close => &CloseRules,
        }
    }
}

/// The issue an action opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateIssue {
    /// The repository it is opened in.
    pub repo: TrackerRepo,
    /// Its title.
    pub title: Title,
    /// Its text, without the marker the write adds.
    pub body: IssueBody,
}

/// The comment an action posts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// Its text, without its marker.
    pub body: CommentBody,
    /// The marker the write ends it with.
    pub marker: CommentMarker,
}

/// The close an action makes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Close {
    /// How the issue is marked as having ended.
    pub reason: CloseReason,
    /// The comment posted before it closes, if any.
    pub comment: Option<CommentBody>,
}

/// What an action writes. A board update carries nothing: it writes the row as the item is when
/// it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionPayload {
    /// Opens an issue.
    CreateIssue(CreateIssue),
    /// Writes the item's row on the board.
    SetFields,
    /// Posts a comment.
    Comment(Comment),
    /// Closes the issue.
    Close(Close),
}

impl ActionPayload {
    /// The kind of write.
    pub const fn kind(&self) -> ActionKind {
        match self {
            Self::CreateIssue(_) => ActionKind::CreateIssue,
            Self::SetFields => ActionKind::SetFields,
            Self::Comment(_) => ActionKind::Comment,
            Self::Close(_) => ActionKind::Close,
        }
    }
}

/// A move an action's state does not allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a tracker action that is {} cannot become {}", from.key(), to.key())]
pub struct ActionTransitionError {
    /// The state it is in.
    pub from: ActionState,
    /// The state it was asked to move to.
    pub to: ActionState,
}

/// A write to the tracker for one item, as stored. Every move of its state counts one version
/// more, so that a write of the action read at an older version is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    /// Its id, in the order it was filed.
    pub id: ActionId,
    /// The item it writes for.
    pub item: ItemId,
    /// The member whose change asked for it, and whose token it is written with; `None` when
    /// nobody's change did (a merge the forge reported), and the tracker's reader writes it.
    pub author: Option<MemberId>,
    /// What it writes.
    pub payload: ActionPayload,
    /// The tracker login it was filed under, when it was filed by a member's own request.
    pub login: Option<ExternalLogin>,
    /// Where it stands.
    pub state: ActionState,
    /// How many times a write was tried.
    pub attempts: u32,
    /// The instant before which it is not tried again, if any.
    pub not_before: Option<OffsetDateTime>,
    /// Why its last attempt did not land, or why it is blocked.
    pub last_error: Option<String>,
    /// What it left behind: the reference of the issue it opened, or why it was cancelled.
    pub result: Option<String>,
    /// How many times it was stored.
    pub version: u32,
    /// When it was filed.
    pub created_at: OffsetDateTime,
    /// When it last changed.
    pub updated_at: OffsetDateTime,
}

impl Action {
    /// A held write landed, leaving `result` behind.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is held.
    pub fn succeed(
        &mut self,
        at: OffsetDateTime,
        result: &str,
    ) -> Result<(), ActionTransitionError> {
        self.only_from(&[ActionState::Held], ActionState::Done)?;
        self.result = Some(result.to_owned());
        self.moved(at, ActionState::Done);
        Ok(())
    }

    /// A held write was sent and its answer never came, so nobody knows whether it landed.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is held.
    pub fn lose(&mut self, at: OffsetDateTime) -> Result<(), ActionTransitionError> {
        self.only_from(&[ActionState::Held], ActionState::Unknown)?;
        self.moved(at, ActionState::Unknown);
        Ok(())
    }

    /// It is never to be made, for `reason`. Blocking spends no attempt.
    ///
    /// # Errors
    /// [`ActionTransitionError`] when it is already finished.
    pub fn block(&mut self, at: OffsetDateTime, reason: &str) -> Result<(), ActionTransitionError> {
        if self.state.is_finished() {
            return Err(ActionTransitionError {
                from: self.state,
                to: ActionState::Blocked,
            });
        }
        self.last_error = Some(reason.to_owned());
        self.moved(at, ActionState::Blocked);
        Ok(())
    }

    /// The tracker refused its author's token, so it waits until they store another. Waiting
    /// spends no attempt.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is held or running.
    pub fn wait_for_token(&mut self, at: OffsetDateTime) -> Result<(), ActionTransitionError> {
        self.only_from(
            &[ActionState::Held, ActionState::Running],
            ActionState::WaitingForToken,
        )?;
        self.moved(at, ActionState::WaitingForToken);
        Ok(())
    }

    /// Its author stored a token, so it goes back in the queue.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it waits for a token.
    pub fn requeue(&mut self, at: OffsetDateTime) -> Result<(), ActionTransitionError> {
        self.only_from(&[ActionState::WaitingForToken], ActionState::Queued)?;
        self.moved(at, ActionState::Queued);
        Ok(())
    }

    /// A later action took its place before it started, for `reason`.
    ///
    /// # Errors
    /// [`ActionTransitionError`] unless it is queued or waits for a token.
    pub fn cancel(
        &mut self,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), ActionTransitionError> {
        self.only_from(
            &[ActionState::Queued, ActionState::WaitingForToken],
            ActionState::Cancelled,
        )?;
        self.result = Some(reason.to_owned());
        self.moved(at, ActionState::Cancelled);
        Ok(())
    }

    fn only_from(
        &self,
        allowed: &[ActionState],
        to: ActionState,
    ) -> Result<(), ActionTransitionError> {
        if allowed.contains(&self.state) {
            Ok(())
        } else {
            Err(ActionTransitionError {
                from: self.state,
                to,
            })
        }
    }

    fn moved(&mut self, at: OffsetDateTime, to: ActionState) {
        self.state = to;
        self.version += 1;
        self.updated_at = at;
    }
}

/// An action to be filed. It starts queued, or held when a member's own request makes its write
/// while it waits; with no attempt made, at its first version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAction {
    /// The item it writes for.
    pub item: ItemId,
    /// The member whose change asked for it, if any.
    pub author: Option<MemberId>,
    /// What it writes.
    pub payload: ActionPayload,
    /// The tracker login a member's own request files it under.
    pub login: Option<ExternalLogin>,
    /// Whether a member's own request holds it.
    pub held: bool,
    /// When it is filed.
    pub at: OffsetDateTime,
}

impl NewAction {
    /// The state it is filed in.
    pub const fn state(&self) -> ActionState {
        if self.held {
            ActionState::Held
        } else {
            ActionState::Queued
        }
    }
}
