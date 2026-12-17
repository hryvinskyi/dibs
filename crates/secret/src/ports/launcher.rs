//! Starting a program with the values it was approved for.

use thiserror::Error;

use super::Withdrawal;
use crate::model::{AbsolutePath, BoundUse, Outcome, Permissions, RunValues};

/// What is to be started.
#[derive(Debug, Clone, Copy)]
pub struct LaunchOrder<'a> {
    /// The use that is covered. It is started by the real paths in it.
    pub bound: &'a BoundUse,
    /// What was permitted.
    pub permissions: Permissions,
    /// The value of each variable.
    pub values: &'a RunValues,
    /// Withdrawn when the one who asked is gone: the program and what it started are ended then.
    pub withdrawal: &'a Withdrawal,
}

/// Why a program did not start. No value was given to anything.
#[derive(Debug, Error)]
pub enum LaunchError {
    /// A file of the use is not the one that was bound any more.
    #[error("{0} changed after it was approved, so nothing was started")]
    Changed(AbsolutePath),
    /// The system did not start it.
    #[error("the program could not be started")]
    NotStarted(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// The one who asked left before the start.
    #[error("nobody waits for the program any more, so nothing was started")]
    Withdrawn,
}

/// Runs a program to its end.
pub trait Launcher: Send + Sync {
    /// Checks every file of the use once more and starts the program, with nothing between the two;
    /// then waits until it ends. A withdrawn program that ended by the signal it was sent is an
    /// outcome like any other.
    ///
    /// # Errors
    /// [`LaunchError`] when it did not start.
    fn launch(&self, order: &LaunchOrder<'_>) -> Result<Outcome, LaunchError>;
}
