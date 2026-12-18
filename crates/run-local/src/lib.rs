//! What a run does on the machine it runs on: it makes a tree, starts agents in it, runs the
//! project's checks on their work, publishes it, and reads the settings that say how. For macOS and Linux: it ends an agent by signals and
//! by the system's list of processes, so the crate is empty elsewhere.
#![cfg(unix)]

mod checks;
mod environment;
mod gh;
mod launch;
mod processes;
mod programs;
mod publish;
mod rounds;
mod settings;
mod supervise;
mod trees;

pub use checks::{Checked, CheckedOutcome, Checker};
pub use environment::{Environment, RUN_VAR};
pub use gh::GhForge;
pub use launch::{Agents, Launched, Outcome, Place};
pub use programs::{ProgramError, Programs, choose, on_path};
pub use publish::{Publication, PublishError, Publisher};
pub use rounds::{HOOKS_SEEN, Progress, Rounds};
pub use settings::{CheckCommand, RunSettings, SettingsError};
pub use trees::{TreeError, Trees, branch_for};
