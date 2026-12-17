//! What a person permits a covered run beyond the operation itself.

use serde::{Deserialize, Serialize};

/// How the program gets a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// Through a descriptor only the program inherits.
    #[default]
    Descriptor,
    /// In an environment variable, which any program of the same user can read while it runs.
    Environment,
}

/// Where the program's output goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    /// Kept sealed, and shown only to the person, in a window of the host process.
    #[default]
    Private,
    /// Given to the one that asked, with the values taken out of it.
    Returned,
}

/// What a rule, or an approval for one run, permits. The default is the strict choice of each. They
/// are no part of an operation's key, and nothing in a request names them: only the person loosens
/// them, in the approval window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permissions {
    /// How the program gets the values.
    pub delivery: Delivery,
    /// Where its output goes.
    pub output: Output,
}
