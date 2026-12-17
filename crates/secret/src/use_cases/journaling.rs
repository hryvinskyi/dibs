//! Writing down what is about to happen.

use std::sync::Arc;

use crate::model::{
    ChainState, JournalEntry, JournalEvent, JournalKey, JournalReading, VaultDocument, VaultId,
};
use crate::ports::{Clock, Journal, JournalUnavailable};

/// Which vault's journal a request is written in, and the key that proves its lines.
pub(super) struct Book {
    vault: VaultId,
    key: JournalKey,
}

impl Book {
    pub(super) fn of(document: &VaultDocument) -> Self {
        Self {
            vault: document.id(),
            key: document.journal_key().clone(),
        }
    }
}

/// The journal, with the time each line is written at.
pub(super) struct Journaling {
    journal: Arc<dyn Journal>,
    clock: Arc<dyn Clock>,
}

impl Journaling {
    pub(super) fn new(journal: Arc<dyn Journal>, clock: Arc<dyn Clock>) -> Self {
        Self { journal, clock }
    }

    /// Writes down that `event` is about to happen. After an error it must not.
    pub(super) fn write(&self, book: &Book, event: JournalEvent) -> Result<(), JournalUnavailable> {
        let entry = JournalEntry {
            at: self.clock.now(),
            event,
        };
        self.journal.append(book.vault, &book.key, &entry)
    }

    /// The journal of the vault that holds `document`. Before there is a vault nothing is written down,
    /// so its journal is empty.
    pub(super) fn read(
        &self,
        document: Option<&VaultDocument>,
    ) -> Result<JournalReading, JournalUnavailable> {
        match document {
            Some(document) => self.journal.read(document.id(), document.journal_key()),
            None => Ok(JournalReading {
                entries: Vec::new(),
                chain: ChainState::Holds,
            }),
        }
    }
}
