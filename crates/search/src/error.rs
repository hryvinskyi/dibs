//! Why a search or an indexing pass failed, each cause with a stable code.

use thiserror::Error;

use yw_app::ports::{EmbedError, StoreError};

/// Why a search or an indexing pass failed. The text is for logs.
#[derive(Debug, Error)]
pub enum SearchError {
    /// The member who asked is no longer in the project.
    #[error("the member is no longer in the project")]
    Unauthorized,
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The embedding model failed.
    #[error(transparent)]
    Embed(#[from] EmbedError),
}

impl SearchError {
    /// The stable code of the cause.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Store(_) => "internal",
            Self::Embed(_) => "embedding_failed",
        }
    }
}
