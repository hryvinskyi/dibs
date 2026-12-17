//! Where private output waits for the person.

use thiserror::Error;

use crate::model::{OutputKey, ProgramOutput, RunId};

/// Why a kept output was not kept or not read.
#[derive(Debug, Error)]
pub enum OutputStoreError {
    /// There is none of that run, or it is gone: only the newest ones are kept, and none over a secret
    /// that was set.
    #[error("there is no output of that run any more")]
    Absent,
    /// It was sealed under another key, or it is damaged.
    #[error("the output of that run cannot be opened")]
    Unreadable,
    /// The place it is kept in failed.
    #[error("the output of a run could not be kept or read")]
    Unavailable(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Keeps the private output of the newest runs, sealed: another program of the same user can read where
/// it is kept. What is sealed is
/// [`ProgramOutput::encode`](crate::model::ProgramOutput::encode), bound to the run's id.
pub trait OutputStore: Send + Sync {
    /// Seals `output` under `key` and keeps it as that of `run`.
    ///
    /// # Errors
    /// [`OutputStoreError::Unavailable`].
    fn keep(
        &self,
        run: RunId,
        key: &OutputKey,
        output: &ProgramOutput,
    ) -> Result<(), OutputStoreError>;

    /// The output of `run`, opened with `key`.
    ///
    /// # Errors
    /// [`OutputStoreError`].
    fn read(&self, run: RunId, key: &OutputKey) -> Result<ProgramOutput, OutputStoreError>;

    /// Deletes every output.
    ///
    /// # Errors
    /// [`OutputStoreError::Unavailable`] when one may still be there.
    fn forget_all(&self) -> Result<(), OutputStoreError>;
}
