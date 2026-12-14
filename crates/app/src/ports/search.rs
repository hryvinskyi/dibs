//! What searching items needs from the world outside: a model that turns texts into vectors, the
//! index the store keeps of every item's text and vector, and the similar items of an item or a
//! text, which the use cases of this crate ask for and another crate answers.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use thiserror::Error;

use yw_domain::ids::{EventId, ItemId, ProjectId};
use yw_domain::item::Stage;

use super::store::{StoreError, StoreResult};

/// The model a vector was made with: its name and the version of its files and pooling. Vectors
/// of two models, or of two versions of one model, are never compared.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModelId {
    name: String,
    version: String,
}

/// Why a name or a version cannot name a model.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ModelIdError {
    /// The text is empty, longer than 100 characters, has whitespace at either end or control
    /// characters.
    #[error("a model's name and version are 1 to 100 characters with no control characters")]
    Malformed,
}

impl ModelId {
    /// The most characters a name or a version holds.
    pub const LONGEST: usize = 100;

    /// The model of this name and version.
    ///
    /// # Errors
    /// [`ModelIdError::Malformed`] when either text breaks the rules of [`ModelIdError`].
    pub fn new(name: &str, version: &str) -> Result<Self, ModelIdError> {
        let fits = |text: &str| {
            !text.is_empty()
                && text.chars().count() <= Self::LONGEST
                && text.trim() == text
                && !text.chars().any(char::is_control)
        };
        if fits(name) && fits(version) {
            Ok(Self {
                name: name.to_owned(),
                version: version.to_owned(),
            })
        } else {
            Err(ModelIdError::Malformed)
        }
    }

    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its version.
    pub fn version(&self) -> &str {
        &self.version
    }
}

impl fmt::Display for ModelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.name, self.version)
    }
}

/// A text's place in a model's space: one or more finite numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Vector(Vec<f32>);

/// Why numbers are not a vector.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum VectorError {
    /// There are none.
    #[error("a vector has at least one number")]
    Empty,
    /// One of them is infinite or not a number.
    #[error("a vector holds finite numbers only")]
    NotFinite,
}

impl Vector {
    /// The vector of these numbers.
    ///
    /// # Errors
    /// [`VectorError`] when there are none or one is not finite.
    pub fn new(values: Vec<f32>) -> Result<Self, VectorError> {
        if values.is_empty() {
            Err(VectorError::Empty)
        } else if values.iter().all(|value| value.is_finite()) {
            Ok(Self(values))
        } else {
            Err(VectorError::NotFinite)
        }
    }

    /// Its numbers.
    pub fn values(&self) -> &[f32] {
        &self.0
    }
}

/// What a text is to the model: some models embed a phrase someone searches with differently from
/// the text it is searched in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    /// A phrase a member searches with.
    Query,
    /// An item's own text, or a text compared with items' texts as their equal.
    Document,
}

/// Why a model could not embed texts. The text is for logs.
#[derive(Debug, Error)]
pub enum EmbedError {
    /// The model failed.
    #[error("the embedding model failed")]
    Failed(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// It answered another number of vectors than it was given texts.
    #[error("the embedding model answered {answered} vectors for {asked} texts")]
    Count {
        /// How many texts it was given.
        asked: usize,
        /// How many vectors it answered.
        answered: usize,
    },
}

/// Turns texts into vectors that lie close when the texts mean the same. It may take long: it is
/// never called while a transaction is open.
#[async_trait]
pub trait Embedder: Send + Sync {
    /// The model and version every vector it makes is made with.
    fn model(&self) -> ModelId;

    /// One vector per text, in the order given.
    ///
    /// # Errors
    /// [`EmbedError`] when the model fails.
    async fn embed(&self, texts: &[String], role: TextRole) -> Result<Vec<Vector>, EmbedError>;
}

/// Whether items are matched by meaning: by the vectors of a model, or by their words alone when
/// no model is configured.
#[derive(Clone)]
pub enum Meaning {
    /// Matched by the vectors this embedder makes, and by their words.
    On(Arc<dyn Embedder>),
    /// Matched by their words alone.
    Off,
}

impl Meaning {
    /// The embedder, when matching by meaning is on.
    pub fn embedder(&self) -> Option<&Arc<dyn Embedder>> {
        match self {
            Self::On(embedder) => Some(embedder),
            Self::Off => None,
        }
    }

    /// The model vectors are made and compared with, when matching by meaning is on.
    pub fn model(&self) -> Option<ModelId> {
        self.embedder().map(|embedder| embedder.model())
    }
}

impl fmt::Debug for Meaning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.model() {
            Some(model) => write!(f, "Meaning::On({model})"),
            None => f.write_str("Meaning::Off"),
        }
    }
}

/// The text of an item the index searches: its title, its summary and its notes, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexedText {
    /// The title.
    pub title: String,
    /// The summary; empty when it has none.
    pub summary: String,
    /// The notes, newest first, joined and cut to the length the index keeps.
    pub notes: String,
}

/// Which items a search of the index looks at, by how far their work got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemScope {
    /// Every item.
    Any,
    /// The items not closed: open, claimed, in review or ready for QA.
    Open,
    /// The items done or dropped.
    Closed,
}

impl ItemScope {
    /// Whether it looks at open items.
    pub const fn takes_open(self) -> bool {
        matches!(self, Self::Any | Self::Open)
    }

    /// Whether it looks at closed items.
    pub const fn takes_closed(self) -> bool {
        matches!(self, Self::Any | Self::Closed)
    }

    /// Whether it looks at an item at this stage.
    pub const fn takes(self, stage: Stage) -> bool {
        if matches!(stage, Stage::Closed) {
            self.takes_closed()
        } else {
            self.takes_open()
        }
    }
}

/// The index of the items' texts and vectors, and how far the indexer read the event log.
#[async_trait]
pub trait ItemIndexRows: Send {
    /// The text the index holds of an item, `None` when it holds none.
    async fn indexed_text(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Option<IndexedText>>;
    /// Stores the text the index searches for an item, in place of what it held.
    async fn put_indexed_text(
        &mut self,
        project: ProjectId,
        item: ItemId,
        text: &IndexedText,
    ) -> StoreResult<()>;
    /// Up to `limit` items in `scope` whose indexed text holds any word of `phrase` (compared
    /// without case), best match first. The phrase is taken as words only: quotes, operators and
    /// other punctuation in it separate words and mean nothing else.
    async fn text_hits(
        &mut self,
        project: ProjectId,
        phrase: &str,
        scope: ItemScope,
        limit: usize,
    ) -> StoreResult<Vec<ItemId>>;
    /// The vector of an item, when one made by this model and version is stored.
    async fn item_vector(
        &mut self,
        project: ProjectId,
        item: ItemId,
        model: &ModelId,
    ) -> StoreResult<Option<Vector>>;
    /// Stores an item's vector with the model and version that made it, in place of the one it
    /// had.
    async fn put_item_vector(
        &mut self,
        project: ProjectId,
        item: ItemId,
        model: &ModelId,
        vector: &Vector,
    ) -> StoreResult<()>;
    /// Removes an item's vector.
    async fn delete_item_vector(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()>;
    /// Every vector made by this model and version of an item in `scope`, by item id.
    async fn item_vectors(
        &mut self,
        project: ProjectId,
        model: &ModelId,
        scope: ItemScope,
    ) -> StoreResult<Vec<(ItemId, Vector)>>;
    /// Up to `limit` items, by id, whose text the index does not hold, or, when a model is given,
    /// that have no vector made by that model and version.
    async fn unindexed_items(
        &mut self,
        project: ProjectId,
        model: Option<&ModelId>,
        limit: usize,
    ) -> StoreResult<Vec<ItemId>>;
    /// The newest event of the project the indexer has read, `None` before it read any.
    async fn index_cursor(&mut self, project: ProjectId) -> StoreResult<Option<EventId>>;
    /// Remembers the newest event of the project the indexer has read.
    async fn set_index_cursor(&mut self, project: ProjectId, read: EventId) -> StoreResult<()>;
}

/// What similar items are looked for to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimilarTo {
    /// An item of the project; it is never similar to itself, nor to an item a member answered
    /// differs from it.
    Item(ItemId),
    /// A text, such as the title of an item about to be created.
    Text(String),
}

/// An item found similar, with how alike it is: higher is more alike.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimilarItem {
    /// The item.
    pub item: ItemId,
    /// How alike: comparable only between the items of one answer.
    pub score: f64,
}

/// Why similar items could not be looked for. The text is for logs.
#[derive(Debug, Error)]
pub enum SimilarityError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Finds the items of a project similar to an item or a text. It may embed a text, so it is never
/// called while a transaction is open.
#[async_trait]
pub trait ItemSimilarity: Send + Sync {
    /// Up to `limit` items in `scope` most similar to `to`, most similar first; fewer when fewer
    /// are alike, and never more than the implementation's own limit.
    ///
    /// # Errors
    /// [`SimilarityError`] when the store fails.
    async fn similar(
        &self,
        project: ProjectId,
        to: &SimilarTo,
        scope: ItemScope,
        limit: usize,
    ) -> Result<Vec<SimilarItem>, SimilarityError>;
}
