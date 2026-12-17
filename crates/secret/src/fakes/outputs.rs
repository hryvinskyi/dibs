//! Private output kept in memory.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use zeroize::Zeroizing;

use super::locked;
use crate::model::{OutputKey, ProgramOutput, RunId};
use crate::ports::{OutputStore, OutputStoreError};

/// Outputs under their run, as the bytes an output is written in. Each is opened only with the key it
/// was kept under. A test can make the place they are in fail.
#[derive(Default)]
pub struct FakeOutputStore {
    kept: Mutex<BTreeMap<RunId, Kept>>,
    failing: AtomicBool,
}

struct Kept {
    key: OutputKey,
    bytes: Zeroizing<Vec<u8>>,
}

impl FakeOutputStore {
    /// Makes every call from now on fail, or work again.
    pub fn set_failing(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    /// The runs an output is kept of.
    pub fn runs(&self) -> Vec<RunId> {
        locked(&self.kept).keys().copied().collect()
    }

    fn reach(&self) -> Result<(), OutputStoreError> {
        if self.failing.load(Ordering::SeqCst) {
            Err(OutputStoreError::Unavailable("the store failed".into()))
        } else {
            Ok(())
        }
    }
}

impl fmt::Debug for FakeOutputStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeOutputStore")
            .field("runs", &self.runs())
            .finish_non_exhaustive()
    }
}

impl OutputStore for FakeOutputStore {
    fn keep(
        &self,
        run: RunId,
        key: &OutputKey,
        output: &ProgramOutput,
    ) -> Result<(), OutputStoreError> {
        self.reach()?;
        let kept = Kept {
            key: key.clone(),
            bytes: output.encode(),
        };
        locked(&self.kept).insert(run, kept);
        Ok(())
    }

    fn read(&self, run: RunId, key: &OutputKey) -> Result<ProgramOutput, OutputStoreError> {
        self.reach()?;
        let kept = locked(&self.kept);
        let kept = kept.get(&run).ok_or(OutputStoreError::Absent)?;
        if kept.key == *key {
            ProgramOutput::decode(&kept.bytes).map_err(|_| OutputStoreError::Unreadable)
        } else {
            Err(OutputStoreError::Unreadable)
        }
    }

    fn forget_all(&self) -> Result<(), OutputStoreError> {
        self.reach()?;
        locked(&self.kept).clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
