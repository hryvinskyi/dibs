//! The vault's document as an item of one keychain file.
//!
//! Any program of the user can add items to that file and delete them, though it cannot read ours: the
//! system gives an item's content only to the program that made it, told by its signature. So an item
//! is never changed in place. One that another program planted would keep the access its planter gave
//! it, and hand over whatever is written to it. Each document goes into an item of its own, under a
//! name nobody could guess, and a pointer outside the keychain says which item is the vault.

mod items;

use std::path::PathBuf;
use std::sync::Arc;

use yw_secret::model::VaultDocument;
use yw_secret::ports::{Random, Vault, VaultError};

use self::items::Items;

/// Keeps the name of the item that is the vault.
pub trait PointerStore: Send + Sync {
    /// The name, or none when none was kept yet.
    ///
    /// # Errors
    /// The failure to read it.
    fn read(&self) -> std::io::Result<Option<String>>;

    /// Keeps `name` in place of the one there, in one step, and returns once that outlasts a crash.
    ///
    /// # Errors
    /// The failure to write it or to make it last. [`read`](Self::read) says then which of the two
    /// names is kept.
    fn write(&self, name: &str) -> std::io::Result<()>;
}

/// What became of the items that are not the vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tidied {
    /// How many were deleted.
    pub deleted: usize,
    /// How many are still there. The system does not say why.
    pub left: usize,
}

/// The vault in one keychain file, which is opened by its path: neither the default keychain nor the
/// search list is looked at.
pub struct KeychainVault {
    keychain: PathBuf,
    service: String,
    pointer: Arc<dyn PointerStore>,
    random: Arc<dyn Random>,
}

impl KeychainVault {
    /// The vault in the items of `service` in the file at `keychain`, an absolute path.
    ///
    /// From the first one on, the keychain asks the person nothing for as long as this process runs.
    ///
    /// # Errors
    /// [`VaultError::Unavailable`] when the path is not absolute or the system would still ask.
    pub fn new(
        keychain: impl Into<PathBuf>,
        service: impl Into<String>,
        pointer: Arc<dyn PointerStore>,
        random: Arc<dyn Random>,
    ) -> Result<Self, VaultError> {
        let keychain = keychain.into();
        // The system would look for a relative path among the person's own keychains.
        if !keychain.is_absolute() {
            return Err(VaultError::Unavailable(
                "a keychain is named by an absolute path".into(),
            ));
        }
        items::silence_keychain()?;
        Ok(Self {
            keychain,
            service: service.into(),
            pointer,
            random,
        })
    }

    /// Deletes every item of the service but the vault, once the vault itself was opened, and says how
    /// many went and how many stayed. Where the service has no item at all, it does nothing. Only for a
    /// process that holds the lock no other host process runs beside: an item another one just made is
    /// not pointed to yet.
    ///
    /// # Errors
    /// [`VaultError::Lost`] when there are items and the pointer names none of them, and what
    /// [`open`](Vault::open) says of a vault that does not open. Nothing was deleted then.
    /// [`VaultError::Unavailable`] can also come after the deletion, when what is left cannot be counted.
    pub fn tidy(&self) -> Result<Tidied, VaultError> {
        let items = self.items()?;
        let Some(vault) = self.current(&items)? else {
            return Ok(Tidied {
                deleted: 0,
                left: 0,
            });
        };
        VaultDocument::decode(&items.read(&vault)?)?;
        let others = || -> Result<usize, VaultError> {
            let accounts = items.accounts()?;
            Ok(accounts
                .iter()
                .filter(|account| account.as_deref() != Some(vault.as_str()))
                .count())
        };
        let found = others()?;
        items.delete_others(&vault)?;
        let left = others()?;
        Ok(Tidied {
            deleted: found.saturating_sub(left),
            left,
        })
    }

    fn items(&self) -> Result<Items<'_>, VaultError> {
        Items::open(&self.keychain, &self.service)
    }

    /// The account of the item that is the vault, or none where there is no item at all.
    fn current(&self, items: &Items<'_>) -> Result<Option<String>, VaultError> {
        let accounts = items.accounts()?;
        if accounts.is_empty() {
            return Ok(None);
        }
        self.pointer
            .read()
            .map_err(unavailable)?
            .filter(|name| accounts.contains(&Some(name.clone())))
            .map(Some)
            .ok_or(VaultError::Lost)
    }

    /// The name of an item nobody could have planted beforehand.
    fn fresh_name(&self) -> Result<String, VaultError> {
        let mut bytes = [0; 16];
        self.random.fill(&mut bytes).map_err(unavailable)?;
        Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
    }
}

impl Vault for KeychainVault {
    fn open(&self) -> Result<VaultDocument, VaultError> {
        let items = self.items()?;
        let vault = self.current(&items)?.ok_or(VaultError::Absent)?;
        Ok(VaultDocument::decode(&items.read(&vault)?)?)
    }

    fn replace(&self, document: &VaultDocument) -> Result<(), VaultError> {
        let items = self.items()?;
        let before = self.current(&items)?;
        if let Some(before) = &before {
            // One that does not open is not the caller's to throw away.
            VaultDocument::decode(&items.read(before)?)?;
        }
        let name = self.fresh_name()?;
        items.add(&name, &document.encode())?;
        if let Err(error) = self.pointer.write(&name) {
            return match self.pointer.read() {
                // It moved, and may move back in a crash: both items stay until the next tidying.
                Ok(Some(now)) if now == name => Ok(()),
                Ok(_) => {
                    items.delete(&name)?;
                    Err(unavailable(error))
                }
                Err(_) => Err(unavailable(error)),
            };
        }
        if let Some(before) = before {
            // The new one is the vault already, so a failure here is no failure of this call. What is
            // left is tidied at the next start.
            let _ = items.delete(&before);
        }
        Ok(())
    }
}

fn unavailable(error: impl std::error::Error + Send + Sync + 'static) -> VaultError {
    VaultError::Unavailable(Box::new(error))
}
