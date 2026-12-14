//! Publishing a work item in the outside tracker on a member's request.

use std::sync::Arc;

use yw_domain::ids::ItemId;
use yw_domain::item::Stage;
use yw_domain::tracker::Publication;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, TrackerRefused};
use crate::named::{NamedItem, Names};
use crate::ports::{EventNotifier, Store};
use crate::publishing::{IssueState, OpenedNow, Plan, Publisher};
use crate::work::Work;

/// What publishing an item did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishOutcome {
    /// It opened the item's issue.
    Opened,
    /// The item had its issue; nothing was opened.
    Existing,
    /// The item's issue is being opened elsewhere; it follows.
    Pending,
}

/// A published item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedItem {
    /// The item as it is now.
    pub item: NamedItem,
    /// Its issue.
    pub issue: IssueState,
    /// What publishing it did.
    pub outcome: PublishOutcome,
}

/// Opens an item's issue in the tracker on a member's request, whatever the project's rule for
/// publishing says, under the member's own token and while they wait. An item that has its issue,
/// or whose issue another request opened while this one asked, is answered as it is, and one
/// whose issue is being opened elsewhere is answered pending, so asking twice opens one issue.
pub struct PublishItem {
    store: Arc<dyn Store>,
    notifier: Arc<dyn EventNotifier>,
    publisher: Publisher,
}

impl PublishItem {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            notifier: deps.notifier.clone(),
            publisher: Publisher::new(deps),
        }
    }

    /// Publishes `item`.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`TrackerRefused::NoTracker`] when the project writes to no tracker,
    /// [`TrackerRefused::ItemClosed`] for a done or dropped item and [`TrackerRefused::Untracked`]
    /// for one whose reference names something yw does not write to; [`TrackerRefused`] when the
    /// member has no usable token, their token is paused, or the call failed; [`AppError::Store`]
    /// when the store fails.
    pub async fn execute(&self, actor: &Actor, item: ItemId) -> Result<PublishedItem, AppError> {
        actor.require_person()?;
        let mut read = Work::begin_reading_for(&*self.store, actor).await?;
        let settings = self.publisher.settings(&mut read).await?;
        let tracker = settings.tracker().ok_or(TrackerRefused::NoTracker)?;
        let state = read
            .item_state(actor.project, item)
            .await?
            .ok_or(AppError::NotFound(Missing::Item(item)))?;
        match tracker.publication(state.external_ref.as_ref()) {
            Publication::Published(reference) => {
                return self
                    .answer(
                        actor,
                        item,
                        IssueState::Opened(reference),
                        PublishOutcome::Existing,
                    )
                    .await;
            }
            Publication::Untracked(reference) => {
                return Err(TrackerRefused::Untracked { reference }.into());
            }
            Publication::Unpublished if state.stage == Stage::Closed => {
                return Err(TrackerRefused::ItemClosed.into());
            }
            Publication::Unpublished => {}
        }
        let plan = self
            .publisher
            .plan(&mut read, actor, &settings, &state, false, true)
            .await?;
        drop(read);
        let opened = match plan {
            Plan::Due(due) => self.publisher.open_now(actor, due, &*self.notifier).await?,
            Plan::Pending | Plan::Nothing => OpenedNow::Pending,
        };
        let (issue, outcome) = match opened {
            OpenedNow::Opened(reference) => (IssueState::Opened(reference), PublishOutcome::Opened),
            OpenedNow::Existing(reference) => {
                (IssueState::Opened(reference), PublishOutcome::Existing)
            }
            OpenedNow::Pending => (IssueState::Pending, PublishOutcome::Pending),
        };
        self.answer(actor, item, issue, outcome).await
    }

    /// The item as it is now, with its issue and what publishing it did.
    async fn answer(
        &self,
        actor: &Actor,
        item: ItemId,
        issue: IssueState,
        outcome: PublishOutcome,
    ) -> Result<PublishedItem, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let record = work
            .item(actor.project, item)
            .await?
            .ok_or(AppError::NotFound(Missing::Item(item)))?;
        Ok(PublishedItem {
            item: Names::load(&mut work).await?.item(record)?,
            issue,
            outcome,
        })
    }
}
