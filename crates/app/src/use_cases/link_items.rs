//! A member relating one item to another.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::event::EventKind;
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::item::{Item, Link, LinkKind};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, Store};
use crate::work::Work;

/// The link a member records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkItemsInput {
    /// The item it is recorded on.
    pub from: ItemId,
    /// The item it points to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
}

/// The link stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkMade {
    /// The link.
    pub link: Link,
    /// The item a `same` link dropped into the other, when it dropped one.
    pub dropped: Option<ItemId>,
    /// Whether the two items were already related this way; nothing changed then.
    pub existing: bool,
}

/// Links one item to another. A `same` link drops the newer of the two into the older in the same
/// transaction, and is refused while the newer is claimed. A pair already related this way — a
/// `differs` answer either way round — is answered as it is and changes nothing.
pub struct LinkItems {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl LinkItems {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Records the link.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::Item`] for a link of an item to itself or a `same` link whose newer item is
    /// claimed; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: LinkItemsInput,
    ) -> Result<LinkMade, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut from = work.aggregate(input.from).await?;
        let mut to = work.aggregate(input.to).await?;
        let stored = work
            .links_of(project, input.from)
            .await?
            .into_iter()
            .find(|link| link.kind == input.kind && link.answers(input.from, input.to));
        if let Some(link) = stored {
            return Ok(LinkMade {
                link,
                dropped: None,
                existing: true,
            });
        }
        let (link, dropped) =
            link_loaded(&mut work, &mut from, &mut to, input.kind, actor.member, now).await?;
        work.commit(&*self.notifier).await?;
        Ok(LinkMade {
            link,
            dropped,
            existing: false,
        })
    }
}

/// Links item `from` to item `to` as `kind` in `work`, by `by` at `now`, and answers the link and
/// the item a `same` link dropped.
///
/// # Errors
/// [`AppError::NotFound`] for an unknown item; [`AppError::Item`] for a link the items refuse;
/// [`AppError::Store`] when the store fails.
pub(crate) async fn record_link(
    work: &mut Work,
    from: ItemId,
    to: ItemId,
    kind: LinkKind,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<(Link, Option<ItemId>), AppError> {
    let mut from = work.aggregate(from).await?;
    let mut to = work.aggregate(to).await?;
    link_loaded(work, &mut from, &mut to, kind, by, now).await
}

/// Links the loaded item `from` to the loaded item `to`, storing the link and both items' changes.
async fn link_loaded(
    work: &mut Work,
    from: &mut Item,
    to: &mut Item,
    kind: LinkKind,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<(Link, Option<ItemId>), AppError> {
    let project = work.project_id();
    let events = from.link(to, kind, by, now)?;
    let dropped = events.iter().find_map(|event| match event {
        EventKind::ItemDropped(dropped) => Some(dropped.item),
        _ => None,
    });
    let link = Link {
        from: from.state().id,
        to: to.state().id,
        kind,
        by,
        at: now,
    };
    work.insert_link(project, &link).await?;
    work.save_item_state(project, to.state()).await?;
    work.save_item(from, now, events).await?;
    Ok((link, dropped))
}
