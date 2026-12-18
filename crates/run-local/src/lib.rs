//! What a run does on the machine it runs on: it makes a tree, starts agents in it, runs the
//! project's checks on their work, and reads the settings that say how. For macOS and Linux: it ends an agent by signals and
//! by the system's list of processes, so the crate is empty elsewhere.
#![cfg(unix)]

mod checks;
mod environment;
mod launch;
mod processes;
mod settings;
mod supervise;
mod trees;

pub use checks::{Checked, CheckedOutcome, Checker};
pub use environment::Environment;
pub use launch::{Agents, Launched, Outcome, Place};
pub use settings::{CheckCommand, RunSettings, SettingsError};
pub use trees::{TreeError, Trees, branch_for};
