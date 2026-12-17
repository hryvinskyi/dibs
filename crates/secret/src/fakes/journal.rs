//! Journals in memory.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::locked;
use crate::model::{JournalEnd, JournalEntry, JournalKey, JournalReading, VaultId};
use crate::ports::{Journal, JournalUnavailable};

/// The text of each vault's journal. A test can change it, as any program of the same user can change
/// the file, and it can make the journal fail.
#[derive(Debug, Default)]
pub struct FakeJournal {
    texts: Mutex<BTreeMap<VaultId, Vec<u8>>>,
    failing: AtomicBool,
}

impl FakeJournal {
    /// Makes every append and every read from now on fail, or work again.
    pub fn set_failing(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    /// Changes the text of the journal of `vault`.
    pub fn tamper(&self, vault: VaultId, change: impl FnOnce(&mut Vec<u8>)) {
        change(locked(&self.texts).entry(vault).or_default());
    }
}

impl FakeJournal {
    fn reach(&self) -> Result<(), JournalUnavailable> {
        if self.failing.load(Ordering::SeqCst) {
            Err(JournalUnavailable("the journal failed".into()))
        } else {
            Ok(())
        }
    }
}

impl Journal for FakeJournal {
    fn append(
        &self,
        vault: VaultId,
        key: &JournalKey,
        entry: &JournalEntry,
    ) -> Result<(), JournalUnavailable> {
        self.reach()?;
        let mut texts = locked(&self.texts);
        let text = texts.entry(vault).or_default();
        let line = entry
            .next_line(&JournalEnd::whole(text.clone()), key)
            .map_err(|error| JournalUnavailable(error.into()))?;
        text.extend(line);
        Ok(())
    }

    fn read(&self, vault: VaultId, key: &JournalKey) -> Result<JournalReading, JournalUnavailable> {
        self.reach()?;
        let texts = locked(&self.texts);
        let text = texts.get(&vault).map_or(&[][..], Vec::as_slice);
        Ok(JournalReading::verify(text, key))
    }
}

#[cfg(test)]
mod tests;
