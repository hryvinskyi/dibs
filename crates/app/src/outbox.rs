//! The outbox: the writes to the outside tracker a change of a published item asks for, filed in
//! the change's own transaction, so they exist exactly when the change committed and never when
//! it did not. Filing applies the rules of each kind of action: a board update arriving while one
//! waits is dropped into it, and an item gets one unfinished issue opening at most.

use time::OffsetDateTime;

use yw_domain::event::EventKind;
use yw_domain::ids::{ActionId, ItemId, MemberId, ProjectId};
use yw_domain::settings::TrackerSettings;
use yw_domain::tracker::{
    Action, ActionPayload, ActionState, Arrival, Close, Comment, CommentBody, CommentMarker,
    Effect, NewAction, effects,
};

use crate::error::AppError;
use crate::ports::{StoreError, Tx};

/// Why an action that took a newer one's place was cancelled.
const SUPERSEDED: &str = "superseded";

/// What filing an action did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Enqueued {
    /// It was filed under this id.
    Inserted(ActionId),
    /// It was not filed: the waiting action of this id makes the same write.
    Merged(ActionId),
}

/// Files `action` on its item in the transaction, as the rules of its kind say: dropped into a
/// waiting action that makes the same write, or filed in place of the actions it supersedes.
///
/// # Errors
/// [`AppError::Store`] when the store fails.
pub(crate) async fn enqueue(
    tx: &mut dyn Tx,
    project: ProjectId,
    action: &NewAction,
) -> Result<Enqueued, AppError> {
    let on_item = tx.tracker_actions_of(project, action.item).await?;
    match action.payload.kind().rules().arrival(&on_item) {
        Arrival::Drop { into } => Ok(Enqueued::Merged(into)),
        Arrival::Insert { cancel } => {
            for superseded in on_item.iter().filter(|known| cancel.contains(&known.id)) {
                cancel_one(tx, project, superseded, action.at).await?;
            }
            Ok(Enqueued::Inserted(
                tx.insert_tracker_action(project, action).await?,
            ))
        }
    }
}

async fn cancel_one(
    tx: &mut dyn Tx,
    project: ProjectId,
    superseded: &Action,
    at: OffsetDateTime,
) -> Result<(), AppError> {
    let mut cancelled = superseded.clone();
    cancelled.cancel(at, SUPERSEDED).map_err(corrupt)?;
    store_moved(tx, project, &cancelled, superseded).await
}

/// Puts back in the queue every action of `member` that waits for their token, now that they
/// stored one.
///
/// # Errors
/// [`AppError::Store`] when the store fails.
pub(crate) async fn requeue_waiting(
    tx: &mut dyn Tx,
    project: ProjectId,
    member: MemberId,
    at: OffsetDateTime,
) -> Result<(), AppError> {
    for waiting in tx.unfinished_tracker_actions_by(project, member).await? {
        if waiting.state != ActionState::WaitingForToken {
            continue;
        }
        let mut queued = waiting.clone();
        queued.requeue(at).map_err(corrupt)?;
        store_moved(tx, project, &queued, &waiting).await?;
    }
    Ok(())
}

/// Ends every unfinished action of `member` blocked for `reason`: nothing is written in their
/// name once they are gone.
///
/// # Errors
/// [`AppError::Store`] when the store fails.
pub(crate) async fn block_unfinished(
    tx: &mut dyn Tx,
    project: ProjectId,
    member: MemberId,
    at: OffsetDateTime,
    reason: &str,
) -> Result<(), AppError> {
    for unfinished in tx.unfinished_tracker_actions_by(project, member).await? {
        let mut blocked = unfinished.clone();
        blocked.block(at, reason).map_err(corrupt)?;
        store_moved(tx, project, &blocked, &unfinished).await?;
    }
    Ok(())
}

/// Stores `moved`, read as `read`; an action changed in between is a store fault, since this
/// transaction holds the write lock.
async fn store_moved(
    tx: &mut dyn Tx,
    project: ProjectId,
    moved: &Action,
    read: &Action,
) -> Result<(), AppError> {
    if tx
        .update_tracker_action(project, moved, read.version)
        .await?
    {
        Ok(())
    } else {
        Err(corrupt(format!(
            "tracker action {} changed while it was read",
            read.id
        )))
    }
}

fn corrupt(what: impl ToString) -> AppError {
    AppError::Store(StoreError::Corrupt {
        what: what.to_string(),
    })
}

/// Files, in the transaction, the actions the events `recorded` ask of the tracker, item by item
/// in the order the items first appear: only for an item whose reference names an issue of a
/// repository the project tracks, and only when the project names a tracker. Each action is
/// authored by `author`, the person whose change it is, or by nobody.
///
/// # Errors
/// [`AppError::Store`] when the store fails; [`AppError::StoredSettings`] when the stored
/// tracker table no longer parses.
pub(crate) async fn project_changes(
    tx: &mut dyn Tx,
    project: ProjectId,
    author: Option<MemberId>,
    recorded: &[(OffsetDateTime, EventKind)],
) -> Result<(), AppError> {
    let Some(&(at, _)) = recorded.last() else {
        return Ok(());
    };
    let Some(document) = tx.settings(project).await? else {
        return Ok(());
    };
    let Some(tracker) =
        TrackerSettings::from_document(&document).map_err(AppError::StoredSettings)?
    else {
        return Ok(());
    };
    let mut by_item: Vec<(ItemId, Vec<EventKind>)> = Vec::new();
    for (_, kind) in recorded {
        let Some(item) = kind.items().first().copied() else {
            continue;
        };
        match by_item.iter_mut().find(|(known, _)| *known == item) {
            Some((_, events)) => events.push(kind.clone()),
            None => by_item.push((item, vec![kind.clone()])),
        }
    }
    for (item, events) in by_item {
        let Some(state) = tx.item_state(project, item).await? else {
            continue;
        };
        if tracker
            .publication(state.external_ref.as_ref())
            .issue()
            .is_none()
        {
            continue;
        }
        for effect in effects(&events, state.stage, &tracker) {
            let payload = payload(tx, project, item, &effect).await?;
            let action = NewAction {
                item,
                author,
                payload,
                login: None,
                held: false,
                at,
            };
            enqueue(tx, project, &action).await?;
        }
    }
    Ok(())
}

/// What an effect writes, with the text it posts read from the store.
async fn payload(
    tx: &mut dyn Tx,
    project: ProjectId,
    item: ItemId,
    effect: &Effect,
) -> Result<ActionPayload, AppError> {
    match effect {
        Effect::SetFields => Ok(ActionPayload::SetFields),
        Effect::EvidenceComment { by, digest } => {
            let given = tx
                .evidence_given(project, item)
                .await?
                .into_iter()
                .find(|given| given.digest == *digest)
                .ok_or_else(|| corrupt(format!("item {item} holds no evidence {digest}")))?;
            let giver = tx
                .member(project, *by)
                .await?
                .ok_or_else(|| corrupt(format!("member {by} gave evidence and is gone")))?;
            Ok(ActionPayload::Comment(Comment {
                body: CommentBody::evidence(&giver.handle, &given.text),
                marker: CommentMarker::evidence(item, digest),
            }))
        }
        Effect::NoteComment { note } => {
            let written = tx
                .notes_of(project, item)
                .await?
                .into_iter()
                .find(|written| written.id == *note)
                .ok_or_else(|| corrupt(format!("item {item} holds no note {note}")))?;
            Ok(ActionPayload::Comment(Comment {
                body: CommentBody::note(&written.text),
                marker: CommentMarker::note(item, *note),
            }))
        }
        Effect::Close { reason, into } => {
            let comment = match into {
                Some(other) => Some(CommentBody::dropped_into(
                    &named(tx, project, *other).await?,
                )),
                None => None,
            };
            Ok(ActionPayload::Close(Close {
                reason: *reason,
                comment,
            }))
        }
    }
}

/// How a comment names another item: by its reference, or by its id in yw.
async fn named(tx: &mut dyn Tx, project: ProjectId, item: ItemId) -> Result<String, AppError> {
    Ok(tx
        .item_state(project, item)
        .await?
        .and_then(|state| state.external_ref)
        .map_or_else(|| format!("item {item}"), |reference| reference.to_string()))
}

#[cfg(test)]
mod tests;
