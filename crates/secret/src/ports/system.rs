//! The processes, the time and the random numbers of the machine.

use thiserror::Error;
use time::OffsetDateTime;

use crate::model::{ProcessId, ProcessIdentity};

/// The processes that run now. What cannot be told is answered as a no.
pub trait Processes: Send + Sync {
    /// Whether `ancestor` started `process`, itself or through others. A process is not its own
    /// ancestor.
    fn is_ancestor(&self, ancestor: ProcessId, process: ProcessId) -> bool;

    /// Who the process of this number is, when there is one.
    fn identify(&self, process: ProcessId) -> Option<ProcessIdentity>;

    /// Whether this very process still runs, and not another one that got its number.
    fn is_alive(&self, process: &ProcessIdentity) -> bool {
        self.identify(process.id)
            .is_some_and(|now| now.is_same_process(process))
    }
}

/// The current time. Nothing in this crate reads the system clock.
pub trait Clock: Send + Sync {
    /// Now, in UTC.
    fn now(&self) -> OffsetDateTime;
}

/// No random number could be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("no random number could be drawn")]
pub struct RandomUnavailable;

/// Random numbers nobody can guess, for keys and ids.
pub trait Random: Send + Sync {
    /// Fills `bytes`.
    ///
    /// # Errors
    /// [`RandomUnavailable`] when it could not. What is in `bytes` then is not to be used.
    fn fill(&self, bytes: &mut [u8]) -> Result<(), RandomUnavailable>;
}
