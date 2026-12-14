//! A member moving an item in the project's queue.

use std::sync::Arc;

use yw_domain::ids::ItemId;
use yw_domain::item::{ChangeReason, Rank};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::ports::{Clock, EventNotifier, Store};
use crate::records::QueuedItem;
use crate::work::Work;

/// Where an item goes in the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveTo {
    /// Just before this item.
    Before(ItemId),
    /// Just after this item.
    After(ItemId),
    /// Before every item.
    Top,
    /// After every item.
    Bottom,
}

/// The move a member asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveItemInput {
    /// The item.
    pub item: ItemId,
    /// Where it goes.
    pub to: MoveTo,
    /// Why.
    pub reason: ChangeReason,
}

/// The move made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovedItem {
    /// The item.
    pub item: ItemId,
    /// Its rank before.
    pub before: Rank,
    /// Its rank now.
    pub after: Rank,
}

/// Moves an item between two neighbours of the project's queue. Only the moved item's rank is
/// written; every other item keeps its own.
pub struct MoveItem {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl MoveItem {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Makes the move.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item or
    /// neighbour, the moved item itself named as its neighbour included; [`AppError::Store`] when
    /// the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: MoveItemInput,
    ) -> Result<MovedItem, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut item = work.aggregate(input.item).await?;
        let queue = work.queue(actor.project).await?;
        let others: Vec<&QueuedItem> = queue.iter().filter(|q| q.id != input.item).collect();
        let (lower, upper) = neighbours(&others, input.to)?;
        let before = item.state().rank.clone();
        let events = item.move_between(lower, upper, actor.member, input.reason, now)?;
        let after = item.state().rank.clone();
        work.save_item(&item, now, events).await?;
        work.commit(&*self.notifier).await?;
        Ok(MovedItem {
            item: input.item,
            before,
            after,
        })
    }
}

/// The ranks a move places an item between, among the other items in queue order.
fn neighbours<'a>(
    others: &[&'a QueuedItem],
    to: MoveTo,
) -> Result<(Option<&'a Rank>, Option<&'a Rank>), AppError> {
    let rank = |at: usize| others.get(at).map(|queued| &queued.rank);
    let position = |id: ItemId| {
        others
            .iter()
            .position(|queued| queued.id == id)
            .ok_or(AppError::NotFound(Missing::Item(id)))
    };
    Ok(match to {
        MoveTo::Top => (None, rank(0)),
        MoveTo::Bottom => (others.len().checked_sub(1).and_then(rank), None),
        MoveTo::Before(id) => {
            let at = position(id)?;
            (at.checked_sub(1).and_then(rank), rank(at))
        }
        MoveTo::After(id) => {
            let at = position(id)?;
            (rank(at), rank(at + 1))
        }
    })
}
