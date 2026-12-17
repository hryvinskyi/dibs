//! Where the vault's document is kept.

use thiserror::Error;

use crate::model::{VaultDocument, VaultFormatError};

/// Why the vault could not be opened or written. Only [`Absent`](Self::Absent) means that there is
/// none: after any other, a new one would take the place of the person's values.
#[derive(Debug, Error)]
pub enum VaultError {
    /// No vault was ever made here.
    #[error("there is no vault yet")]
    Absent,
    /// There are vault items, and nothing says which one is the vault. None of them is opened, deleted
    /// or written.
    #[error("the vault is lost: its items are there, and which one is the vault is not known")]
    Lost,
    /// The keychain it is in is locked.
    #[error("the keychain that holds the vault is locked")]
    Locked,
    /// The system does not let this program read it.
    #[error("the system refused access to the vault")]
    Refused,
    /// What it holds is no document this build reads.
    #[error(transparent)]
    Damaged(#[from] VaultFormatError),
    /// The keychain failed otherwise.
    #[error("the vault could not be reached")]
    Unavailable(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// The vault's one document. Opening, changing and replacing it are one step only under a lock of the
/// caller.
pub trait Vault: Send + Sync {
    /// The document.
    ///
    /// # Errors
    /// [`VaultError`]. No answer is waited for that only a person could give.
    fn open(&self) -> Result<VaultDocument, VaultError>;

    /// Keeps `document` in place of the one there, or as the first one. After an error the one there
    /// before is still the vault.
    ///
    /// # Errors
    /// [`VaultError`], and [`VaultError::Lost`] without writing anything where [`open`](Self::open)
    /// says so.
    fn replace(&self, document: &VaultDocument) -> Result<(), VaultError>;
}
