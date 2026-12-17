//! Private output as sealed files.

use std::cmp::Reverse;
use std::fmt;
use std::io::Write;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use thiserror::Error;
use zeroize::Zeroizing;

use yw_secret::model::{OutputKey, ProgramOutput, RunId};
use yw_secret::ports::{OutputStore, OutputStoreError, Random};

use crate::directory::{Listed, read_at_most};
use crate::{Places, PrivateDirectory};

/// How many outputs are kept.
const KEPT: usize = 20;

/// What every name of a file with an output ends with.
const SUFFIX: &str = ".sealed";

/// What the associated data starts with, so that nothing sealed for another use opens as an output.
const CONTEXT: &[u8] = b"yw secret output v1\0";

const NONCE_BYTES: usize = 24;
const TAG_BYTES: usize = 16;

/// The private output of the newest twenty runs, each in a file of its own, named by the run's id: a
/// nonce of 24 bytes, drawn for that file alone, and the output under XChaCha20-Poly1305, with the
/// run's id as associated data. So a file opens as that of its own run, under the key it was sealed
/// with, as long as no byte of it changed.
///
/// The files are told apart by the time they changed. A program that sets that time, or that puts
/// files of its own beside them, can have one deleted early, as it could delete it itself.
pub struct SealedOutputs {
    places: Places,
    random: Arc<dyn Random>,
    turn: Mutex<()>,
}

/// The cipher takes no text this long.
#[derive(Debug, Error)]
#[error("the output could not be sealed")]
struct NotSealed;

impl SealedOutputs {
    /// The outputs kept in `places`, with the nonces drawn from `random`.
    pub fn new(places: Places, random: Arc<dyn Random>) -> Self {
        Self {
            places,
            random,
            turn: Mutex::new(()),
        }
    }

    /// Waits for the others that write or delete. It guards no data, so one that a failed thread left
    /// is as good as any.
    fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the file of `run` holds.
    fn seal(
        &self,
        run: RunId,
        key: &OutputKey,
        output: &ProgramOutput,
    ) -> Result<Vec<u8>, OutputStoreError> {
        let mut nonce = [0; NONCE_BYTES];
        self.random.fill(&mut nonce).map_err(unavailable)?;
        let text = output.encode();
        let payload = Payload {
            msg: &text,
            aad: &associated(run),
        };
        let sealed = cipher(key)
            .encrypt(&XNonce::from(nonce), payload)
            .map_err(|_| unavailable(NotSealed))?;
        Ok([nonce.as_slice(), &sealed].concat())
    }
}

impl fmt::Debug for SealedOutputs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SealedOutputs")
            .field("places", &self.places)
            .finish_non_exhaustive()
    }
}

impl OutputStore for SealedOutputs {
    fn keep(
        &self,
        run: RunId,
        key: &OutputKey,
        output: &ProgramOutput,
    ) -> Result<(), OutputStoreError> {
        let sealed = self.seal(run, key, output)?;
        let _turn = self.turn();
        let directory = self.places.open_outputs().map_err(unavailable)?;
        let mut kept = outputs(&directory)?;
        kept.sort_by_key(|output| Reverse(output.changed));
        for old in kept.iter().skip(KEPT - 1) {
            directory.remove(&old.name).map_err(unavailable)?;
        }
        directory
            .create(&file_name(run))
            .map_err(unavailable)?
            .write_all(&sealed)
            .map_err(unavailable)
    }

    fn read(&self, run: RunId, key: &OutputKey) -> Result<ProgramOutput, OutputStoreError> {
        let directory = self.places.open_outputs().map_err(unavailable)?;
        let file = directory
            .open(&file_name(run))
            .map_err(unavailable)?
            .ok_or(OutputStoreError::Absent)?;
        let sealed = read_at_most(&file, longest())
            .map_err(unavailable)?
            .ok_or(OutputStoreError::Unreadable)?;
        open(run, key, &sealed).ok_or(OutputStoreError::Unreadable)
    }

    fn forget_all(&self) -> Result<(), OutputStoreError> {
        let _turn = self.turn();
        let directory = self.places.open_outputs().map_err(unavailable)?;
        outputs(&directory)?
            .iter()
            .try_for_each(|output| directory.remove(&output.name))
            .map_err(unavailable)
    }
}

/// The files in `directory` that are named as an output is.
fn outputs(directory: &PrivateDirectory) -> Result<Vec<Listed>, OutputStoreError> {
    let mut files = directory.files().map_err(unavailable)?;
    files.retain(|file| {
        file.name
            .strip_suffix(SUFFIX)
            .is_some_and(|run| RunId::parse(run).is_ok())
    });
    Ok(files)
}

/// The output of `run` in `sealed`, when the key proves it.
fn open(run: RunId, key: &OutputKey, sealed: &[u8]) -> Option<ProgramOutput> {
    let (nonce, sealed) = sealed.split_first_chunk::<NONCE_BYTES>()?;
    let payload = Payload {
        msg: sealed,
        aad: &associated(run),
    };
    let text = cipher(key).decrypt(&XNonce::from(*nonce), payload).ok()?;
    ProgramOutput::decode(&Zeroizing::new(text)).ok()
}

/// The length of the file of an output of as many bytes as a program may write.
fn longest() -> usize {
    NONCE_BYTES + ProgramOutput::default().encode().len() + ProgramOutput::MAX_BYTES + TAG_BYTES
}

fn cipher(key: &OutputKey) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new(<&Key>::from(key.expose()))
}

fn associated(run: RunId) -> Vec<u8> {
    [CONTEXT, run.as_bytes()].concat()
}

fn file_name(run: RunId) -> String {
    format!("{run}{SUFFIX}")
}

fn unavailable(error: impl std::error::Error + Send + Sync + 'static) -> OutputStoreError {
    OutputStoreError::Unavailable(Box::new(error))
}
