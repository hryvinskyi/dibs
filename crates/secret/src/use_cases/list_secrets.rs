//! The names of the secrets.

use std::sync::Arc;

use super::vault_desk::VaultDesk;
use super::{Dependencies, SecretError};
use crate::model::SecretName;

/// Lists the names of the secrets, and nothing else of them.
pub struct ListSecrets {
    vault: Arc<VaultDesk>,
}

impl ListSecrets {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            vault: deps.vault.clone(),
        }
    }

    /// The names, in order. Before the first secret is set there are none.
    ///
    /// # Errors
    /// [`SecretError::Vault`].
    pub fn execute(&self) -> Result<Vec<SecretName>, SecretError> {
        let document = self.vault.step().open()?;
        Ok(document
            .iter()
            .flat_map(|document| document.names().cloned())
            .collect())
    }
}

#[cfg(test)]
mod tests;
