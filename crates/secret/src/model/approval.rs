//! What a person answers when a use is put to them.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::bound::Fixed;
use super::permissions::Permissions;

/// How long an approval lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// For this run.
    Once,
    /// Until the process it is tied to ends.
    Task,
    /// Until the rule is revoked or a secret it names is set.
    Always,
}

/// What the person chose. It counts only after they authenticated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Approval {
    /// How long it lasts.
    pub scope: Scope,
    /// How many arguments stay fixed: at least 1 and at most as many as were shown, or all.
    pub fixed: Fixed,
    /// What is permitted.
    pub permissions: Permissions,
}

/// Why the person's answer is not a yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Declined {
    /// The person refused, closed the window or did not authenticate.
    #[error("it was refused")]
    Refused,
    /// No answer came in time.
    #[error("nobody answered in time")]
    TimedOut,
    /// The one who asked is gone.
    #[error("the one who asked is gone")]
    Withdrawn,
    /// The person could not be asked.
    #[error("the person could not be asked")]
    Unavailable,
}
