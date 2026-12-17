//! Processes a rule may be tied to.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::path::AbsolutePath;

/// The number of a process that can ask: 2 to `i32::MAX`.
///
/// 1, the system's first process, is an ancestor of every other one and ends only with the system, so
/// a rule tied to it would cover everything for good. 0 and what is past the kernel's own range
/// address groups of processes when a signal is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct ProcessId(u32);

/// Why a number is no process that can ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("this is not the number of a process that can ask")]
pub struct ProcessIdError;

impl ProcessId {
    /// The process of this number, or none when no process of that number can ask.
    pub fn new(number: u32) -> Option<Self> {
        (number > 1 && i32::try_from(number).is_ok()).then_some(Self(number))
    }

    /// Its number.
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for ProcessId {
    type Error = ProcessIdError;

    fn try_from(number: u32) -> Result<Self, Self::Error> {
        Self::new(number).ok_or(ProcessIdError)
    }
}

impl From<ProcessId> for u32 {
    fn from(process: ProcessId) -> Self {
        process.get()
    }
}

/// One process, told apart from a later one that got its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessIdentity {
    /// Its number.
    pub id: ProcessId,
    /// When it started, as exactly as the system says it.
    pub started: OffsetDateTime,
    /// The real path of the program it runs, for the person to recognise it by. There is none once its
    /// file is gone: an update takes it away while the process runs on.
    pub program: Option<AbsolutePath>,
}

impl ProcessIdentity {
    /// Whether both are the same process: its number and its start. The program does not count, since
    /// a process can replace the one it runs and go on.
    pub fn is_same_process(&self, other: &Self) -> bool {
        self.id == other.id && self.started == other.started
    }
}
