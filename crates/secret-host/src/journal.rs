//! The journal as a file.

use std::io::{self, Write};
use std::os::unix::fs::FileExt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use yw_secret::model::{JournalEnd, JournalEntry, JournalKey, JournalReading, VaultId};
use yw_secret::ports::{Journal, JournalUnavailable};

use crate::directory::read_at_most;
use crate::{Fault, HostError, Places, PrivateDirectory};

/// The largest journal that is read, in bytes. It is enough for some hundred thousand runs, and it
/// keeps a file another program blew up from taking all memory.
const MOST: usize = 256 * 1024 * 1024;

/// The journals as files, one for each vault, named by its id.
///
/// Appends take turns within one value of this type, so a host process has one, and the lock it holds
/// on its places keeps a second host process away. Two that append side by side would leave a journal
/// that reads as tampered with, and lose nothing.
///
/// A journal only grows. One that is larger than 256 MiB is neither read nor written any more: nothing
/// is recorded then until the person moves the file away.
#[derive(Debug)]
pub struct JournalFile {
    places: Places,
    turn: Mutex<()>,
}

impl JournalFile {
    /// The journals in `places`.
    pub fn new(places: Places) -> Self {
        Self {
            places,
            turn: Mutex::new(()),
        }
    }

    /// Waits for the others in this process. The lock guards the file and no data of its own, so one
    /// that a failed thread left is as good as any.
    fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Journal for JournalFile {
    fn append(
        &self,
        vault: VaultId,
        key: &JournalKey,
        entry: &JournalEntry,
    ) -> Result<(), JournalUnavailable> {
        let _turn = self.turn();
        let directory = self.places.open_journals().map_err(unavailable)?;
        let name = file_name(vault);
        let mut file = directory.open_or_create(&name).map_err(unavailable)?;
        let length = file.metadata().map_err(unavailable)?.len();
        if length > MOST as u64 {
            return Err(too_large(&directory, &name));
        }
        let end =
            read_end(length, |from, bytes| file.read_exact_at(bytes, from)).map_err(unavailable)?;
        if length == 0 {
            // Before the first line, so that a line that is there is in a file that would outlast a
            // crash.
            directory.sync().map_err(unavailable)?;
        }
        let line = entry.next_line(&end, key).map_err(unavailable)?;
        file.write_all(&line).map_err(unavailable)?;
        file.sync_all().map_err(unavailable)
    }

    fn read(&self, vault: VaultId, key: &JournalKey) -> Result<JournalReading, JournalUnavailable> {
        let _turn = self.turn();
        let directory = self.places.open_journals().map_err(unavailable)?;
        let name = file_name(vault);
        let journal = match directory.open(&name).map_err(unavailable)? {
            Some(file) => read_at_most(&file, MOST)
                .map_err(unavailable)?
                .ok_or_else(|| too_large(&directory, &name))?,
            None => Vec::new(),
        };
        Ok(JournalReading::verify(&journal, key))
    }
}

/// How much of the end of a journal is read first. A line is far shorter than that.
const FIRST_READ: u64 = 64 * 1024;

/// The end of a journal of `length` bytes, which `read_at` reads from a place on. The last whole line is
/// almost always among the first bytes read; where it is not, four times as many are read each time.
fn read_end(
    length: u64,
    mut read_at: impl FnMut(u64, &mut [u8]) -> io::Result<()>,
) -> io::Result<JournalEnd> {
    let mut size = FIRST_READ;
    loop {
        let from = length.saturating_sub(size);
        let mut bytes = vec![0; usize::try_from(length - from).map_err(io::Error::other)?];
        read_at(from, &mut bytes)?;
        if from == 0 {
            return Ok(JournalEnd::whole(bytes));
        }
        if let Some(end) = JournalEnd::of_longer(bytes) {
            return Ok(end);
        }
        size = size.saturating_mul(4);
    }
}

fn file_name(vault: VaultId) -> String {
    format!("{vault}.jsonl")
}

fn unavailable(error: impl std::error::Error + Send + Sync + 'static) -> JournalUnavailable {
    JournalUnavailable(Box::new(error))
}

fn too_large(directory: &PrivateDirectory, name: &str) -> JournalUnavailable {
    unavailable(HostError::Refused {
        path: directory.path().join(name),
        fault: Fault::TooMuch,
    })
}

#[cfg(test)]
mod tests;
