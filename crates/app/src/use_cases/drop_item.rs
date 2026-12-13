//! A member dropping an item.

use std::sync::Arc;

use yw_domain::ids::ItemId;
use yw_domain::item::DropReason;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, Store};
use crate::work::Work;

/// The drop a member asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropItemInput {
    /// The item.
    pub item: ItemId,
    /// Why it will not be done.
    pub reason: DropReason,
}

/// The item dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DroppedItem {
    /// The item.
    pub item: ItemId,
}

/// Drops an open item with a reason: it is closed and will not be done. A claimed item is
/// refused until its holder releases it.
pub struct DropItem {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl DropItem {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Drops the item.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::Item`] for a claimed, done or dropped item; [`AppError::Store`] when the store
    /// fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: DropItemInput,
    ) -> Result<DroppedItem, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut item = work.aggregate(input.item).await?;
        let events = item.drop_item(input.reason, actor.member, now)?;
        work.save_item(&item, now, events).await?;
        work.commit(&*self.notifier).await?;
        Ok(DroppedItem { item: input.item })
    }
}
