//! What a run does on the machine it runs on. For macOS and Linux: it ends an agent by signals and
//! by the system's list of processes, so the crate is empty elsewhere.
#![cfg(unix)]

mod environment;
mod launch;
mod processes;

pub use environment::Environment;
pub use launch::{Agents, Launched, Outcome, Place};
