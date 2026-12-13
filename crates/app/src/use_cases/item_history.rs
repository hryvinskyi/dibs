//! An item's history: the events that name it, newest first.

use std::collections::BTreeMap;
use std::sync::Arc;

use yw_domain::ids::ItemId;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::named::{NamedEvent, Names};
use crate::paging::{HistoryCursor, Page};
use crate::ports::Store;
use crate::use_cases::list_events::visible;
use crate::work::Work;

/// One page of an item's history.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryPage {
    /// The events of the page the caller may see, newest first, each with the handles of the
    /// members it names.
    pub events: Vec<NamedEvent>,
    /// Where the next, older page starts; `None` when the page reached the item's first event.
    pub next: Option<HistoryCursor>,
}

/// Reads an item's history page by page, through the index of the items each event names. A page
/// reads as many events as it holds and shows those the caller may see, so a page may show fewer
/// than its size and still be followed by another.
pub struct ItemHistory {
    store: Arc<dyn Store>,
}

impl ItemHistory {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// One page of the item's history.
    ///
    /// # Errors
    /// [`AppError::NotFound`] when the project has no such item; [`AppError::Store`] when the store
    /// fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        item: ItemId,
        page: Page<HistoryCursor>,
    ) -> Result<HistoryPage, AppError> {
        let project = actor.project;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        if work.item_stage(project, item).await?.is_none() {
            return Err(AppError::NotFound(Missing::Item(item)));
        }
        let size = page.size.get();
        let before = page.after.map(HistoryCursor::before);
        let read = work.item_events(project, item, before, size).await?;
        let next = read
            .last()
            .filter(|_| read.len() == size)
            .map(|event| HistoryCursor::from(event.id));
        let mut threads = BTreeMap::new();
        for id in read.iter().filter_map(|event| event.kind.thread()) {
            if !threads.contains_key(&id)
                && let Some(thread) = work.thread(project, id).await?
            {
                threads.insert(id, thread);
            }
        }
        let names = Names::load(&mut work).await?;
        let events = read
            .into_iter()
            .filter(|event| visible(actor, &event.kind, &threads))
            .map(|event| names.event(event))
            .collect::<Result<_, AppError>>()?;
        Ok(HistoryPage { events, next })
    }
}
