//! Where the journal is written.

use thiserror::Error;

use crate::model::{JournalEntry, JournalKey, JournalReading, VaultId};

/// The journal could not be written or read. The step an entry was to record is then not done.
#[derive(Debug, Error)]
#[error("the journal could not be written or read")]
pub struct JournalUnavailable(#[source] pub Box<dyn std::error::Error + Send + Sync>);

/// The journals, one for each vault. The text of one is the model's:
/// [`JournalEntry::next_line`](crate::model::JournalEntry::next_line) gives the bytes to add to it, and
/// [`JournalReading::verify`](crate::model::JournalReading::verify) reads it.
pub trait Journal: Send + Sync {
    /// Writes `entry` at the end of the journal of `vault` and returns once it would outlast a crash
    /// of the machine. To look at the last line, chain to it, write and sync is one step, and no other
    /// append comes between. What an earlier crash left of a line stays as it is.
    ///
    /// # Errors
    /// [`JournalUnavailable`]. Part of the line may be there then.
    fn append(
        &self,
        vault: VaultId,
        key: &JournalKey,
        entry: &JournalEntry,
    ) -> Result<(), JournalUnavailable>;

    /// The journal of `vault`, as far as `key` proves it. One that was never written is empty.
    ///
    /// # Errors
    /// [`JournalUnavailable`]. A journal that was tampered with is none: the reading says so.
    fn read(&self, vault: VaultId, key: &JournalKey) -> Result<JournalReading, JournalUnavailable>;
}
