//! A member searches their project's items with a phrase.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_app::Actor;
use yw_app::ports::{ItemScope, Meaning, Store, TextRole};
use yw_domain::ids::ItemId;
use yw_domain::item::{ExternalRef, ItemStatus, Stage, Summary, Title};

use crate::error::SearchError;
use crate::ranking::{Probe, embed_probe, rank};

/// The most items a search answers.
pub const MOST_HITS: usize = 10;

/// Whether a search matched by meaning as well as by words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeaningUsed {
    /// By meaning and by words.
    On,
    /// By words alone: no model is configured, it failed, or the phrase is blank.
    Off,
}

/// An item a search found.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    /// Its id.
    pub item: ItemId,
    /// Its reference in an outside tracker.
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Its claim state.
    pub status: ItemStatus,
    /// How far its work got.
    pub stage: Stage,
    /// What it is about.
    pub summary: Summary,
    /// How well it matched: comparable only between the hits of one answer.
    pub score: f64,
}

/// What a search found, best match first.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchAnswer {
    /// The items found.
    pub hits: Vec<SearchHit>,
    /// Whether they were matched by meaning as well.
    pub meaning: MeaningUsed,
}

/// Searches a project's items, open or closed, by the words and the meaning of a phrase.
pub struct SearchItems {
    store: Arc<dyn Store>,
    meaning: Meaning,
}

impl SearchItems {
    /// The search over `store`, matching by meaning as `meaning` says.
    pub fn new(store: Arc<dyn Store>, meaning: Meaning) -> Self {
        Self { store, meaning }
    }

    /// Up to `limit` items of the member's project, and never more than [`MOST_HITS`], that match
    /// `phrase`, best first.
    ///
    /// # Errors
    /// [`SearchError::Unauthorized`] when the member is no longer in the project;
    /// [`SearchError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        phrase: &str,
        limit: usize,
    ) -> Result<SearchAnswer, SearchError> {
        let limit = limit.clamp(1, MOST_HITS);
        let vector = embed_probe(&self.meaning, phrase, TextRole::Query).await;
        let meaning = if vector.is_some() {
            MeaningUsed::On
        } else {
            MeaningUsed::Off
        };
        let mut tx = self.store.read().await?;
        let present = tx
            .member(actor.project, actor.member)
            .await?
            .is_some_and(|member| member.is_present());
        if !present {
            return Err(SearchError::Unauthorized);
        }
        let probe = Probe {
            phrase,
            vector: vector.as_ref().map(|(model, vector)| (model, vector)),
        };
        let ranked = rank(
            &mut *tx,
            actor.project,
            &probe,
            ItemScope::Any,
            &BTreeSet::new(),
        )
        .await?;
        let mut hits = Vec::with_capacity(limit);
        for (item, score) in ranked.into_iter().take(limit) {
            if let Some(state) = tx.item_state(actor.project, item).await? {
                hits.push(SearchHit {
                    item,
                    external_ref: state.external_ref,
                    title: state.title,
                    status: state.status,
                    stage: state.stage,
                    summary: state.summary,
                    score,
                });
            }
        }
        Ok(SearchAnswer { hits, meaning })
    }
}
