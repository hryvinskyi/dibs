//! What happened for one work item.

use super::{Dependencies, ReadJournal, SecretError};
use crate::model::{ChainState, ItemLabel, ItemSummary};

/// The summary of a work item, with what its journal is worth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalSummary {
    /// The counts and the operations.
    pub summary: ItemSummary,
    /// Whether the journal they were read from holds.
    pub chain: ChainState,
}

/// Sums up what the journal says of one work item, to be handed on as evidence.
pub struct SummariseItem {
    journal: ReadJournal,
}

impl SummariseItem {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            journal: ReadJournal::new(deps),
        }
    }

    /// The summary of `item`. One that nothing was run for has an empty one.
    ///
    /// # Errors
    /// [`SecretError::Vault`] and [`SecretError::Journal`].
    pub fn execute(&self, item: &ItemLabel) -> Result<JournalSummary, SecretError> {
        let reading = self.journal.execute()?;
        Ok(JournalSummary {
            summary: ItemSummary::of(&reading.entries, item),
            chain: reading.chain,
        })
    }
}
