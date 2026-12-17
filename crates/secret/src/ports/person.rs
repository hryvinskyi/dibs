//! What is put to the person: windows of the host process and the system's authentication.
//!
//! A call that waits takes a limit and a [`Withdrawal`]. When either comes first, the window or the
//! prompt closes, and an answer given after it does not count.

use std::time::Duration;

use thiserror::Error;

use super::Withdrawal;
use crate::model::{
    Approval, BoundUse, Declined, ProcessIdentity, ProgramOutput, Reason, RunId, SecretName,
    SecretValue,
};

/// What the approval window shows.
#[derive(Debug, Clone, Copy)]
pub struct ApprovalAsk<'a> {
    /// What would run, every argument fixed, with the texts to read.
    pub bound: &'a BoundUse,
    /// Why, in the asker's words.
    pub reason: &'a Reason,
    /// The process a rule for this task would be tied to. Without one, that choice is not offered.
    pub task: Option<&'a ProcessIdentity>,
}

/// Asks the person whether a use may run.
pub trait Approver: Send + Sync {
    /// Shows `ask` and waits for the choice.
    ///
    /// # Errors
    /// [`Declined`] for everything but a choice to let it run.
    fn approve(
        &self,
        ask: &ApprovalAsk<'_>,
        limit: Duration,
        withdrawal: &Withdrawal,
    ) -> Result<Approval, Declined>;
}

/// Which value the person is to type.
#[derive(Debug, Clone, Copy)]
pub struct SecretAsk<'a> {
    /// The secret's name.
    pub name: &'a SecretName,
    /// Whether it has a value already, which this one replaces.
    pub replaces: bool,
}

/// Takes a value from the person, in a window of the host process and nowhere else.
pub trait SecretEntry: Send + Sync {
    /// Asks for the value, twice, and waits for it.
    ///
    /// # Errors
    /// [`Declined`] when none was given.
    fn enter(
        &self,
        ask: &SecretAsk<'_>,
        limit: Duration,
        withdrawal: &Withdrawal,
    ) -> Result<SecretValue, Declined>;
}

/// The system's own authentication of the person at the machine.
pub trait Authenticator: Send + Sync {
    /// Asks the person to authenticate, anew each time, under a `reason` that says what they confirm.
    /// The text is shown as it is, so the caller has made it safe to show. It returns only once the
    /// prompt is gone.
    ///
    /// # Errors
    /// [`Declined`] for everything but a success in time. Any failure of the system is one.
    fn confirm(
        &self,
        reason: &str,
        limit: Duration,
        withdrawal: &Withdrawal,
    ) -> Result<(), Declined>;
}

/// No window could be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the window could not be opened")]
pub struct WindowUnavailable;

/// Shows private output to the person, after they authenticated.
pub trait OutputWindow: Send + Sync {
    /// Opens a window with the output of `run`. It does not wait until the window is closed.
    ///
    /// # Errors
    /// [`WindowUnavailable`] when there is none to open.
    fn show(&self, run: RunId, output: &ProgramOutput) -> Result<(), WindowUnavailable>;
}
