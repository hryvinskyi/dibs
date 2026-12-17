//! The ports: what the use cases need from the world outside, as traits this crate owns. Adapters
//! implement them and the composition roots inject them; no use case names an adapter.
//!
//! Every call is synchronous and may be made from any thread. A call that waits for the person or for
//! a program takes a [`Withdrawal`], and one that waits for the person a limit as well.

mod binder;
mod journal;
mod launcher;
mod outputs;
mod person;
mod system;
mod vault;
mod withdrawal;

pub use binder::{BindProblem, Binder, FileProblem, InterpreterProblem};
pub use journal::{Journal, JournalUnavailable};
pub use launcher::{LaunchError, LaunchOrder, Launcher};
pub use outputs::{OutputStore, OutputStoreError};
pub use person::{
    ApprovalAsk, Approver, Authenticator, OutputWindow, SecretAsk, SecretEntry, WindowUnavailable,
};
pub use system::{Clock, Processes, Random, RandomUnavailable};
pub use vault::{Vault, VaultError};
pub use withdrawal::Withdrawal;
