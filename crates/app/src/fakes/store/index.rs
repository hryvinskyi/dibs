//! The search index of the in-memory store: texts matched by their words, compared without case,
//! the best match being the one holding most of the phrase's words; vectors kept with the model
//! that made them.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_domain::ids::{EventId, ItemId, ProjectId};
use yw_domain::item::Stage;

use super::MemoryTx;
use crate::ports::{IndexedText, ItemIndexRows, ItemScope, ModelId, StoreResult, Vector};

/// Every project's index.
#[derive(Debug, Clone, Default)]
pub(super) struct IndexState {
    texts: BTreeMap<(ProjectId, ItemId), IndexedText>,
    vectors: BTreeMap<(ProjectId, ItemId), (ModelId, Vector)>,
    cursors: BTreeMap<ProjectId, EventId>,
}

impl IndexState {
    /// Every item a row of the index names.
    pub(super) fn items(&self) -> impl Iterator<Item = (ProjectId, ItemId)> + '_ {
        self.texts.keys().chain(self.vectors.keys()).copied()
    }
}

/// The words of a text, in lower case.
fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

impl MemoryTx {
    /// The stage of an item of the project, when it exists.
    fn stage_of(&self, project: ProjectId, item: ItemId) -> Option<Stage> {
        self.work
            .item_parts
            .get(&(project, item))
            .map(|parts| parts.stage)
    }

    fn in_scope(&self, project: ProjectId, item: ItemId, scope: ItemScope) -> bool {
        self.stage_of(project, item)
            .is_some_and(|stage| scope.takes(stage))
    }
}

#[async_trait]
impl ItemIndexRows for MemoryTx {
    async fn indexed_text(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Option<IndexedText>> {
        Ok(self.work.index.texts.get(&(project, item)).cloned())
    }

    async fn put_indexed_text(
        &mut self,
        project: ProjectId,
        item: ItemId,
        text: &IndexedText,
    ) -> StoreResult<()> {
        self.work.index.texts.insert((project, item), text.clone());
        Ok(())
    }

    async fn text_hits(
        &mut self,
        project: ProjectId,
        phrase: &str,
        scope: ItemScope,
        limit: usize,
    ) -> StoreResult<Vec<ItemId>> {
        let wanted = words(phrase);
        let mut found: Vec<(usize, ItemId)> = self
            .work
            .index
            .texts
            .iter()
            .filter(|((p, item), _)| *p == project && self.in_scope(project, *item, scope))
            .filter_map(|((_, item), text)| {
                let held = words(&format!("{} {} {}", text.title, text.summary, text.notes));
                let shared = wanted.intersection(&held).count();
                (shared > 0).then_some((shared, *item))
            })
            .collect();
        found.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
        Ok(found
            .into_iter()
            .take(limit)
            .map(|(_, item)| item)
            .collect())
    }

    async fn item_vector(
        &mut self,
        project: ProjectId,
        item: ItemId,
        model: &ModelId,
    ) -> StoreResult<Option<Vector>> {
        Ok(self
            .work
            .index
            .vectors
            .get(&(project, item))
            .filter(|(made_by, _)| made_by == model)
            .map(|(_, vector)| vector.clone()))
    }

    async fn put_item_vector(
        &mut self,
        project: ProjectId,
        item: ItemId,
        model: &ModelId,
        vector: &Vector,
    ) -> StoreResult<()> {
        self.work
            .index
            .vectors
            .insert((project, item), (model.clone(), vector.clone()));
        Ok(())
    }

    async fn delete_item_vector(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()> {
        self.work.index.vectors.remove(&(project, item));
        Ok(())
    }

    async fn item_vectors(
        &mut self,
        project: ProjectId,
        model: &ModelId,
        scope: ItemScope,
    ) -> StoreResult<Vec<(ItemId, Vector)>> {
        Ok(self
            .work
            .index
            .vectors
            .iter()
            .filter(|((p, item), (made_by, _))| {
                *p == project && made_by == model && self.in_scope(project, *item, scope)
            })
            .map(|((_, item), (_, vector))| (*item, vector.clone()))
            .collect())
    }

    async fn unindexed_items(
        &mut self,
        project: ProjectId,
        model: Option<&ModelId>,
        limit: usize,
    ) -> StoreResult<Vec<ItemId>> {
        let index = &self.work.index;
        Ok(self
            .work
            .items
            .keys()
            .filter(|(p, _)| *p == project)
            .filter(|key| {
                !index.texts.contains_key(key)
                    || model.is_some_and(|model| {
                        index
                            .vectors
                            .get(key)
                            .is_none_or(|(made_by, _)| made_by != model)
                    })
            })
            .take(limit)
            .map(|(_, item)| *item)
            .collect())
    }

    async fn index_cursor(&mut self, project: ProjectId) -> StoreResult<Option<EventId>> {
        Ok(self.work.index.cursors.get(&project).copied())
    }

    async fn set_index_cursor(&mut self, project: ProjectId, read: EventId) -> StoreResult<()> {
        self.work.index.cursors.insert(project, read);
        Ok(())
    }
}
