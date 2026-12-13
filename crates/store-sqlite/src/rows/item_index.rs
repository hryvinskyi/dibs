//! The search index: each item's text, searched through the full-text table that follows it; each
//! item's vector with the model that made it; and how far the indexer read each project's log.
//!
//! A phrase is searched as its words: it is split at every character that is not a letter or a
//! digit, and each word is quoted, so no quote, operator or column name in it reaches the
//! full-text query language. A row matches when it holds any of the words; rows are ranked by BM25.

use async_trait::async_trait;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{IndexedText, ItemIndexRows, ItemScope, ModelId, StoreResult, Vector};
use yw_domain::ids::{EventId, ItemId, ProjectId};

use crate::SqliteTx;
use crate::codec::{Fields, int};

/// The most words of a phrase searched; the rest are left out.
const MOST_WORDS: usize = 64;

/// The full-text query that matches any word of `phrase`, `None` when it has no word.
fn any_word(phrase: &str) -> Option<String> {
    let words: Vec<String> = phrase
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(MOST_WORDS)
        .map(|word| format!("\"{word}\""))
        .collect();
    (!words.is_empty()).then(|| words.join(" OR "))
}

/// A count as the integer a `LIMIT` takes.
fn limit_of(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX)
}

/// A vector as the bytes of its numbers, little-endian.
fn vector_bytes(vector: &Vector) -> Vec<u8> {
    vector
        .values()
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// The vector a row's `vector` column holds.
fn vector_of(row: &SqliteRow) -> StoreResult<Vector> {
    let fields = Fields::of(row, "item_vectors");
    let bytes: Vec<u8> = row
        .try_get("vector")
        .map_err(|error| fields.bad("vector", error))?;
    let (numbers, rest) = bytes.as_chunks::<4>();
    if !rest.is_empty() {
        return Err(fields.bad("vector", "a length that is not a multiple of four"));
    }
    let values = numbers
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    Vector::new(values).map_err(|error| fields.bad("vector", error))
}

fn item_of(row: &SqliteRow, table: &'static str) -> StoreResult<ItemId> {
    Fields::of(row, table).number("item_id").map(ItemId)
}

#[async_trait]
impl ItemIndexRows for SqliteTx {
    async fn indexed_text(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Option<IndexedText>> {
        let statement = sqlx::query(
            "SELECT title, summary, notes FROM item_text WHERE project_id = ?1 AND item_id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        self.optional(statement)
            .await?
            .map(|row| {
                let fields = Fields::of(&row, "item_text");
                Ok(IndexedText {
                    title: fields.text("title")?,
                    summary: fields.text("summary")?,
                    notes: fields.text("notes")?,
                })
            })
            .transpose()
    }

    async fn put_indexed_text(
        &mut self,
        project: ProjectId,
        item: ItemId,
        text: &IndexedText,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO item_text (project_id, item_id, title, summary, notes) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT (project_id, item_id) DO UPDATE SET \
             title = excluded.title, summary = excluded.summary, notes = excluded.notes",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?)
        .bind(text.title.clone())
        .bind(text.summary.clone())
        .bind(text.notes.clone());
        self.run(statement).await?;
        Ok(())
    }

    async fn text_hits(
        &mut self,
        project: ProjectId,
        phrase: &str,
        scope: ItemScope,
        limit: usize,
    ) -> StoreResult<Vec<ItemId>> {
        let Some(query) = any_word(phrase) else {
            return Ok(Vec::new());
        };
        let statement = sqlx::query(
            "SELECT t.item_id FROM item_text_words w \
             JOIN item_text t ON t.id = w.rowid \
             JOIN items i ON i.project_id = t.project_id AND i.id = t.item_id \
             WHERE item_text_words MATCH ?1 AND t.project_id = ?2 \
               AND ((i.stage <> 'closed' AND ?3) OR (i.stage = 'closed' AND ?4)) \
             ORDER BY w.rank, t.item_id LIMIT ?5",
        )
        .bind(query)
        .bind(int(project.get())?)
        .bind(scope.takes_open())
        .bind(scope.takes_closed())
        .bind(limit_of(limit));
        self.all(statement)
            .await?
            .iter()
            .map(|row| item_of(row, "item_text"))
            .collect()
    }

    async fn item_vector(
        &mut self,
        project: ProjectId,
        item: ItemId,
        model: &ModelId,
    ) -> StoreResult<Option<Vector>> {
        let statement = sqlx::query(
            "SELECT vector FROM item_vectors \
             WHERE project_id = ?1 AND item_id = ?2 AND model = ?3 AND version = ?4",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?)
        .bind(model.name().to_owned())
        .bind(model.version().to_owned());
        self.optional(statement)
            .await?
            .map(|row| vector_of(&row))
            .transpose()
    }

    async fn put_item_vector(
        &mut self,
        project: ProjectId,
        item: ItemId,
        model: &ModelId,
        vector: &Vector,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO item_vectors (project_id, item_id, model, version, vector) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT (project_id, item_id) DO UPDATE SET \
             model = excluded.model, version = excluded.version, vector = excluded.vector",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?)
        .bind(model.name().to_owned())
        .bind(model.version().to_owned())
        .bind(vector_bytes(vector));
        self.run(statement).await?;
        Ok(())
    }

    async fn delete_item_vector(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()> {
        let statement =
            sqlx::query("DELETE FROM item_vectors WHERE project_id = ?1 AND item_id = ?2")
                .bind(int(project.get())?)
                .bind(int(item.get())?);
        self.run(statement).await?;
        Ok(())
    }

    async fn item_vectors(
        &mut self,
        project: ProjectId,
        model: &ModelId,
        scope: ItemScope,
    ) -> StoreResult<Vec<(ItemId, Vector)>> {
        let statement = sqlx::query(
            "SELECT v.item_id, v.vector FROM item_vectors v \
             JOIN items i ON i.project_id = v.project_id AND i.id = v.item_id \
             WHERE v.project_id = ?1 AND v.model = ?2 AND v.version = ?3 \
               AND ((i.stage <> 'closed' AND ?4) OR (i.stage = 'closed' AND ?5)) \
             ORDER BY v.item_id",
        )
        .bind(int(project.get())?)
        .bind(model.name().to_owned())
        .bind(model.version().to_owned())
        .bind(scope.takes_open())
        .bind(scope.takes_closed());
        self.all(statement)
            .await?
            .iter()
            .map(|row| Ok((item_of(row, "item_vectors")?, vector_of(row)?)))
            .collect()
    }

    async fn unindexed_items(
        &mut self,
        project: ProjectId,
        model: Option<&ModelId>,
        limit: usize,
    ) -> StoreResult<Vec<ItemId>> {
        let statement = sqlx::query(
            "SELECT i.id AS item_id FROM items i \
             LEFT JOIN item_text t ON t.project_id = i.project_id AND t.item_id = i.id \
             LEFT JOIN item_vectors v ON v.project_id = i.project_id AND v.item_id = i.id \
               AND v.model = ?2 AND v.version = ?3 \
             WHERE i.project_id = ?1 AND (t.id IS NULL OR (?4 AND v.item_id IS NULL)) \
             ORDER BY i.id LIMIT ?5",
        )
        .bind(int(project.get())?)
        .bind(model.map(|model| model.name().to_owned()))
        .bind(model.map(|model| model.version().to_owned()))
        .bind(model.is_some())
        .bind(limit_of(limit));
        self.all(statement)
            .await?
            .iter()
            .map(|row| item_of(row, "items"))
            .collect()
    }

    async fn index_cursor(&mut self, project: ProjectId) -> StoreResult<Option<EventId>> {
        let statement = sqlx::query("SELECT event_id FROM search_cursors WHERE project_id = ?1")
            .bind(int(project.get())?);
        self.optional(statement)
            .await?
            .map(|row| {
                Fields::of(&row, "search_cursors")
                    .number("event_id")
                    .map(EventId)
            })
            .transpose()
    }

    async fn set_index_cursor(&mut self, project: ProjectId, read: EventId) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO search_cursors (project_id, event_id) VALUES (?1, ?2) \
             ON CONFLICT (project_id) DO UPDATE SET event_id = excluded.event_id",
        )
        .bind(int(project.get())?)
        .bind(int(read.get())?);
        self.run(statement).await?;
        Ok(())
    }
}
