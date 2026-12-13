//! A member moving a claimed item's stage.

use std::sync::Arc;

use yw_domain::claim::decide_hand_on;
use yw_domain::event::{AreasHandedOn, EventKind};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::ItemId;
use yw_domain::item::{ChangeReason, SourceStatus, Stage};
use yw_domain::ref_scheme::RefSchemeRegistry;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, IdGen, Store, StoreError};
use crate::use_cases::handover::{Handovers, give_areas_up};
use crate::work::Work;

/// The state a claim that reached `ready_for_qa` by a member's move records as the one it moved
/// to when it hands its areas on.
const READY_FOR_QA: &str = "ready_for_qa";

/// The move a member asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetStageInput {
    /// The item.
    pub item: ItemId,
    /// The stage it moves to: `claimed`, `in_review` or `ready_for_qa`.
    pub stage: Stage,
    /// The stages it may move from; at any other the item is left as it is and nothing is
    /// refused, so asking again is harmless. `None` moves it from any.
    pub only_from: Option<Vec<Stage>>,
    /// Why.
    pub reason: ChangeReason,
}

/// Where the stage stands after the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageSet {
    /// The item.
    pub item: ItemId,
    /// The stage it was at.
    pub from: Stage,
    /// The stage it is at now; the same as `from` when nothing moved.
    pub to: Stage,
}

/// Moves a claimed item's stage between `claimed`, `in_review` and `ready_for_qa`; any member may.
/// Work that waits to be checked holds no areas: a move into `ready_for_qa` hands every area the
/// claim holds or waits for on, in the same transaction, and the claim keeps the item.
pub struct SetStage {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl SetStage {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// Moves the stage.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::Item`] for a stage a member may not move to, or an item nobody claims;
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor, input: SetStageInput) -> Result<StageSet, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let mut item = work.aggregate(input.item).await?;
        let from = item.state().stage;
        let events = item.set_stage(
            input.stage,
            input.only_from.as_deref(),
            actor.member,
            input.reason,
            now,
        )?;
        let moved = !events.is_empty();
        let to = item.state().stage;
        work.save_item(&item, now, events).await?;
        if moved && to == Stage::ReadyForQa {
            self.hand_on(&mut work, input.item, now).await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(StageSet {
            item: input.item,
            from,
            to,
        })
    }

    /// Gives up every area the claim on the item holds or waits for, keeping the claim.
    async fn hand_on(
        &self,
        work: &mut Work,
        item: ItemId,
        now: time::OffsetDateTime,
    ) -> Result<(), AppError> {
        let project = work.project_id();
        let Some(claim) = work.claim(project, item).await? else {
            return Ok(());
        };
        let narrowed = decide_hand_on(&claim);
        if narrowed.areas.is_empty() {
            return Ok(());
        }
        let state = SourceStatus::parse(READY_FOR_QA).map_err(|error| {
            AppError::Store(StoreError::Corrupt {
                what: format!("the hand-on state: {error}"),
            })
        })?;
        let event = EventKind::AreasHandedOn(AreasHandedOn {
            item,
            member: claim.member,
            areas: narrowed.areas.clone(),
            state,
        });
        let settings = work.project_settings(&self.hot_rules).await?;
        let handovers = Handovers {
            ids: &*self.ids,
            schemes: &self.ref_schemes,
            settings: &settings,
            now,
        };
        give_areas_up(work, &narrowed, event, &handovers).await?;
        Ok(())
    }
}
