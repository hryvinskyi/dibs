//! Reading the journal.

use std::sync::Arc;

use super::journaling::Journaling;
use super::vault_desk::VaultDesk;
use super::{Dependencies, SecretError};
use crate::model::JournalReading;

/// Reads what happened, with the verdict on whether the journal is as it was written.
pub struct ReadJournal {
    vault: Arc<VaultDesk>,
    journal: Arc<Journaling>,
}

impl ReadJournal {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            vault: deps.vault.clone(),
            journal: deps.journal.clone(),
        }
    }

    /// The whole journal, as far as its key proves it. Before the first secret is set it is empty.
    ///
    /// # Errors
    /// [`SecretError::Vault`] and [`SecretError::Journal`]. A journal that was tampered with is none:
    /// the reading says so.
    pub fn execute(&self) -> Result<JournalReading, SecretError> {
        let document = self.vault.step().open()?;
        Ok(self.journal.read(document.as_ref())?)
    }
}

#[cfg(test)]
mod tests;
