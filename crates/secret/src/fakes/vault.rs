//! A vault in memory.

use std::sync::Mutex;

use super::locked;
use crate::model::VaultDocument;
use crate::ports::{Vault, VaultError};

/// What stands between a vault and its item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Barrier {
    PointerLost,
    Locked,
    Refused,
    Unavailable,
}

/// A vault of one item, kept as the bytes a document is written in. It is absent until the first
/// document is kept, and it is as the test leaves it: without its item or its pointer, locked, or
/// damaged.
#[derive(Debug, Default)]
pub struct FakeVault {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    item: Option<Vec<u8>>,
    barrier: Option<Barrier>,
    written: usize,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("item", &self.item.as_ref().map(Vec::len))
            .field("barrier", &self.barrier)
            .field("written", &self.written)
            .finish()
    }
}

impl FakeVault {
    /// A vault that holds `document`.
    pub fn holding(document: &VaultDocument) -> Self {
        let vault = Self::default();
        vault.plant(document);
        vault
    }

    /// Puts `document` in place of the item, as another program of the same user can.
    pub fn plant(&self, document: &VaultDocument) {
        locked(&self.state).item = Some(document.encode().to_vec());
    }

    /// Deletes the item, as another program of the same user can: there is no vault any more.
    pub fn delete_item(&self) {
        locked(&self.state).item = None;
    }

    /// Changes one byte of the item.
    pub fn damage(&self) {
        if let Some(last) = locked(&self.state)
            .item
            .as_mut()
            .and_then(|item| item.last_mut())
        {
            *last ^= 1;
        }
    }

    /// Forgets which item is the vault.
    pub fn lose_pointer(&self) {
        self.set_barrier(Some(Barrier::PointerLost));
    }

    /// Finds out again which item is the vault.
    pub fn find_pointer(&self) {
        self.set_barrier(None);
    }

    /// Locks the keychain.
    pub fn lock(&self) {
        self.set_barrier(Some(Barrier::Locked));
    }

    /// Makes the system refuse this program.
    pub fn refuse(&self) {
        self.set_barrier(Some(Barrier::Refused));
    }

    /// Makes the keychain fail.
    pub fn fail(&self) {
        self.set_barrier(Some(Barrier::Unavailable));
    }

    /// Takes away whatever [`lock`](Self::lock), [`refuse`](Self::refuse), [`fail`](Self::fail) or
    /// [`lose_pointer`](Self::lose_pointer) put in the way.
    pub fn recover(&self) {
        self.set_barrier(None);
    }

    /// How often a document was kept through the port.
    pub fn written(&self) -> usize {
        locked(&self.state).written
    }

    fn set_barrier(&self, barrier: Option<Barrier>) {
        locked(&self.state).barrier = barrier;
    }
}

impl State {
    /// The state behind the barrier, when none is in the way. A pointer that names nothing is lost only
    /// while there are items.
    fn reach(&mut self) -> Result<&mut Self, VaultError> {
        match self.barrier {
            Some(Barrier::PointerLost) if self.item.is_some() => Err(VaultError::Lost),
            None | Some(Barrier::PointerLost) => Ok(self),
            Some(Barrier::Locked) => Err(VaultError::Locked),
            Some(Barrier::Refused) => Err(VaultError::Refused),
            Some(Barrier::Unavailable) => {
                Err(VaultError::Unavailable("the keychain failed".into()))
            }
        }
    }
}

impl Vault for FakeVault {
    fn open(&self) -> Result<VaultDocument, VaultError> {
        let mut state = locked(&self.state);
        let item = state.reach()?.item.as_ref().ok_or(VaultError::Absent)?;
        Ok(VaultDocument::decode(item)?)
    }

    fn replace(&self, document: &VaultDocument) -> Result<(), VaultError> {
        let mut state = locked(&self.state);
        let state = state.reach()?;
        state.item = Some(document.encode().to_vec());
        state.barrier = None;
        state.written += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
