//! What a composition root hands to the use cases, and what they share.

use std::sync::Arc;

use super::covering::Covering;
use super::journaling::Journaling;
use super::person::PersonDesk;
use super::task_rules::TaskRules;
use super::vault_desk::VaultDesk;
use crate::ports::{
    Approver, Authenticator, Binder, Clock, Journal, Launcher, OutputStore, OutputWindow,
    Processes, Random, SecretEntry, Vault,
};

/// The adapters of one host process.
#[derive(Clone)]
pub struct Ports {
    /// Where the values and the rules are.
    pub vault: Arc<dyn Vault>,
    /// Where what happened is written.
    pub journal: Arc<dyn Journal>,
    /// Finds the files behind a request.
    pub binder: Arc<dyn Binder>,
    /// Starts programs.
    pub launcher: Arc<dyn Launcher>,
    /// Where private output waits.
    pub outputs: Arc<dyn OutputStore>,
    /// The approval window.
    pub approver: Arc<dyn Approver>,
    /// The window a value is typed in.
    pub secret_entry: Arc<dyn SecretEntry>,
    /// The system's authentication.
    pub authenticator: Arc<dyn Authenticator>,
    /// The window private output is shown in.
    pub output_window: Arc<dyn OutputWindow>,
    /// The processes that run.
    pub processes: Arc<dyn Processes>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// The random numbers.
    pub random: Arc<dyn Random>,
}

/// Everything a use case is built from: the adapters, the two locks, and the rules for tasks, which are
/// nowhere but here. A host process makes it once, and builds every use case from that one or a clone
/// of it, which shares the same locks and rules. Each use case keeps only the parts it uses.
#[derive(Clone)]
pub struct Dependencies {
    pub(super) vault: Arc<VaultDesk>,
    pub(super) person: Arc<PersonDesk>,
    pub(super) tasks: Arc<TaskRules>,
    pub(super) covering: Arc<Covering>,
    pub(super) journal: Arc<Journaling>,
    pub(super) launcher: Arc<dyn Launcher>,
    pub(super) outputs: Arc<dyn OutputStore>,
    pub(super) approver: Arc<dyn Approver>,
    pub(super) secret_entry: Arc<dyn SecretEntry>,
    pub(super) authenticator: Arc<dyn Authenticator>,
    pub(super) output_window: Arc<dyn OutputWindow>,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) random: Arc<dyn Random>,
}

impl Dependencies {
    /// What the use cases of one host process are built from. No rule for a task is in force yet.
    pub fn new(ports: Ports) -> Self {
        let vault = Arc::new(VaultDesk::new(ports.vault));
        let tasks = Arc::new(TaskRules::new(ports.processes.clone()));
        Self {
            covering: Arc::new(Covering::new(
                vault.clone(),
                tasks.clone(),
                ports.binder,
                ports.processes,
            )),
            person: Arc::new(PersonDesk::new(ports.clock.clone())),
            journal: Arc::new(Journaling::new(ports.journal, ports.clock.clone())),
            vault,
            tasks,
            launcher: ports.launcher,
            outputs: ports.outputs,
            approver: ports.approver,
            secret_entry: ports.secret_entry,
            authenticator: ports.authenticator,
            output_window: ports.output_window,
            clock: ports.clock,
            random: ports.random,
        }
    }
}
