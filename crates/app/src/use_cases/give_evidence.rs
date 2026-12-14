//! Evidence given on an item: what was verified, where, with what result.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::ids::{ItemId, MemberId};
use yw_domain::item::{Evidence, ItemError, ItemStatus};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::evidence::digest_of;
use crate::ports::{Clock, EventNotifier, Store};
use crate::records::GivenEvidence;
use crate::work::Work;

/// Evidence for a done item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiveEvidenceInput {
    /// The item.
    pub item: ItemId,
    /// The evidence.
    pub evidence: Evidence,
}

/// Whether evidence was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvidenceTaken {
    /// `false` when the item already held the same evidence, which is kept once.
    pub recorded: bool,
}

/// Gives evidence to an item whose claim was completed before it was checked, as a merge
/// completes one before its work is verified. Evidence for a claimed item goes with its
/// completion; an open or dropped item takes none.
pub struct GiveEvidence {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl GiveEvidence {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Takes the evidence.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an unknown item;
    /// [`AppError::Item`] for an item that is not done; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: GiveEvidenceInput,
    ) -> Result<EvidenceTaken, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let status = work.aggregate(input.item).await?.state().status;
        if status != ItemStatus::Done {
            return Err(ItemError::EvidenceNotAccepted { status }.into());
        }
        let recorded =
            take_evidence(&mut work, input.item, &input.evidence, actor.member, now).await?;
        work.commit(&*self.notifier).await?;
        Ok(EvidenceTaken { recorded })
    }
}

/// Takes evidence on an item inside the work unit: kept in its own record and recorded as given,
/// unless the item already holds the same evidence. Answers whether it was taken.
pub(crate) async fn take_evidence(
    work: &mut Work,
    id: ItemId,
    evidence: &Evidence,
    by: MemberId,
    now: OffsetDateTime,
) -> Result<bool, AppError> {
    let mut item = work.aggregate(id).await?;
    let digest = digest_of(evidence)?;
    let events = item.add_evidence(evidence, digest.clone(), by, now)?;
    if events.is_empty() {
        return Ok(false);
    }
    let project = work.project_id();
    work.insert_evidence(
        project,
        &GivenEvidence {
            item: id,
            by,
            at: now,
            text: evidence.clone(),
            digest,
        },
    )
    .await?;
    work.save_item(&item, now, events).await?;
    Ok(true)
}
