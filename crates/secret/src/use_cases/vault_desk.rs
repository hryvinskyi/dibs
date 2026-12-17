//! The vault behind its lock.

use std::sync::{Arc, Mutex, MutexGuard};

use super::SecretError;
use crate::model::VaultDocument;
use crate::ports::{Vault, VaultError};
use crate::sync::locked;

/// The vault, reached only by one at a time. Otherwise a rule that is saved while a secret is set would
/// put an older document over the newer one; and a reader could follow the pointer to an item that a
/// writer is just taking away.
///
/// What is behind the lock is the vault itself, which keeps its document whole or not at all. So the
/// lock is taken also after a thread failed while it held it.
pub(super) struct VaultDesk {
    vault: Arc<dyn Vault>,
    lock: Mutex<()>,
    /// Raised by each thread that finds the lock taken.
    #[cfg(test)]
    pub(super) lined_up: super::testing::Signal,
}

impl VaultDesk {
    pub(super) fn new(vault: Arc<dyn Vault>) -> Self {
        Self {
            vault,
            lock: Mutex::default(),
            #[cfg(test)]
            lined_up: super::testing::Signal::default(),
        }
    }

    /// Takes the vault for one step: nobody else opens or changes it until the step is dropped. Nothing
    /// that waits for a person or a program belongs in it.
    pub(super) fn step(&self) -> VaultStep<'_> {
        #[cfg(test)]
        if matches!(
            self.lock.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        ) {
            self.lined_up.raise();
        }
        VaultStep {
            vault: &*self.vault,
            _lock: locked(&self.lock),
        }
    }
}

/// The vault for as long as one step takes.
pub(super) struct VaultStep<'a> {
    vault: &'a dyn Vault,
    _lock: MutexGuard<'a, ()>,
}

impl VaultStep<'_> {
    /// The document, or none when no vault was ever made. Any other reason not to open it is an error,
    /// so that a vault that is there is never taken for one that is not.
    pub(super) fn open(&self) -> Result<Option<VaultDocument>, SecretError> {
        match self.vault.open() {
            Ok(document) => Ok(Some(document)),
            Err(VaultError::Absent) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Keeps `document` in place of the one this step opened.
    pub(super) fn replace(&self, document: &VaultDocument) -> Result<(), SecretError> {
        Ok(self.vault.replace(document)?)
    }
}
