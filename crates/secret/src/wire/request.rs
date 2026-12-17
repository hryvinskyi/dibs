//! What the command line asks.

use serde::{Deserialize, Serialize};

use crate::model::{ItemLabel, OperationKey, RunId, RunRequest, SecretName, UseRequest};

/// A request. No field of any of them can hold a secret's value, and a field that is not known is
/// refused and not passed over: [`Set`](Self::Set) carries a name, and the value is typed in the host
/// process's window. Nor can a request ask for free arguments, returned output or delivery through the
/// environment: those the person chooses in the approval window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    /// The first message of a connection.
    Hello {
        /// The version of the protocol the command line speaks.
        protocol: u32,
    },
    /// The names of the secrets.
    List,
    /// Opens the window to type the value of a secret in, new or in place of the one it has.
    Set {
        /// The secret's name.
        name: SecretName,
    },
    /// Whether a use would run unasked. Nothing runs, asks or is written down.
    Check(UseRequest),
    /// Runs a use, once it is covered or approved.
    Run(RunRequest),
    /// The rules, the saved ones and those for a task.
    Rules,
    /// Ends a rule, saved or for a task.
    Revoke {
        /// Its key.
        key: OperationKey,
    },
    /// The journal.
    Log,
    /// The counts and the operation keys of one work item.
    Summary {
        /// The item.
        item: ItemLabel,
    },
    /// Shows the private output of a run to the person, in the host process's window.
    OpenOutput {
        /// The run.
        run: RunId,
    },
}
