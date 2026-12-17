//! Why a request was not done.

use thiserror::Error;

use crate::model::{AbsolutePath, Declined, OperationKey, RunId, UnknownSecret, WhyNot};
use crate::ports::{
    BindProblem, JournalUnavailable, OutputStoreError, RandomUnavailable, VaultError,
    WindowUnavailable,
};

/// What was not there any more as the person approved it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Changed {
    /// A file holds something else.
    #[error("{0} changed after it was approved, so nothing was started")]
    File(AbsolutePath),
    /// A secret of the run has another value, or none.
    #[error("a secret was set after the run was approved, so nothing was started")]
    Secret,
    /// The rule is not in force any more.
    #[error("the rule for this run ended before it started, so nothing was started")]
    Rule,
}

/// Why a request was not done. Its sentences repeat nothing of the system's own errors: those are the
/// sources, which are for the host process's log and not for the one who asked.
#[derive(Debug, Error)]
pub enum SecretError {
    /// The person did not say yes.
    #[error(transparent)]
    Declined(#[from] Declined),
    /// Too many others wait for the person.
    #[error("too many others wait for the person to answer")]
    Busy,
    /// There is no secret of that name.
    #[error(transparent)]
    UnknownSecret(#[from] UnknownSecret),
    /// There is no rule under that key.
    #[error("there is no rule with the key {0}")]
    UnknownRule(OperationKey),
    /// There is no output of that run, or none any more.
    #[error("there is no output of the run {0} any more")]
    UnknownOutput(RunId),
    /// The request cannot be bound to files.
    #[error(transparent)]
    CannotBind(#[from] BindProblem),
    /// Something changed between the approval and the start.
    #[error(transparent)]
    Changed(#[from] Changed),
    /// The system did not start the program.
    #[error("the program could not be started")]
    NotStarted(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// The vault did not open, or did not keep what was to be kept. That there is none yet is never
    /// told this way.
    #[error(transparent)]
    Vault(#[from] VaultError),
    /// The journal was not written or read. The step its line was for is not done.
    #[error(transparent)]
    Journal(#[from] JournalUnavailable),
    /// Private output was not kept, read or deleted.
    #[error(transparent)]
    Output(OutputStoreError),
    /// There was no window to show the output in.
    #[error(transparent)]
    NoWindow(#[from] WindowUnavailable),
    /// No random number was drawn, so there was nothing to make a key or an id of.
    #[error(transparent)]
    Random(#[from] RandomUnavailable),
}

impl SecretError {
    /// What the journal says when this kept a program from starting; none for what it has no word for.
    pub(super) fn why_not(&self) -> Option<WhyNot> {
        match self {
            Self::Declined(declined) => Some((*declined).into()),
            Self::Busy => Some(WhyNot::Busy),
            Self::Changed(_) => Some(WhyNot::Changed),
            Self::NotStarted(_) => Some(WhyNot::NotStarted),
            Self::Vault(_) => Some(WhyNot::VaultUnavailable),
            Self::UnknownSecret(_)
            | Self::UnknownRule(_)
            | Self::UnknownOutput(_)
            | Self::CannotBind(_)
            | Self::Journal(_)
            | Self::Output(_)
            | Self::NoWindow(_)
            | Self::Random(_) => None,
        }
    }
}
