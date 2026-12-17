//! The rules in force.

use std::sync::Arc;

use super::task_rules::TaskRules;
use super::vault_desk::VaultDesk;
use super::{Dependencies, SecretError};
use crate::model::{ProcessId, Rule};

/// The rules in force, each list in the order of the keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesInForce {
    /// Those the vault keeps.
    pub saved: Vec<Rule>,
    /// Those for a task, with the process each ends with.
    pub for_task: Vec<(ProcessId, Rule)>,
}

/// Lists the rules under which a use runs unasked.
pub struct ListRules {
    vault: Arc<VaultDesk>,
    tasks: Arc<TaskRules>,
}

impl ListRules {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            vault: deps.vault.clone(),
            tasks: deps.tasks.clone(),
        }
    }

    /// The rules. Without a vault there is no secret to use, so there are none.
    ///
    /// # Errors
    /// [`SecretError::Vault`].
    pub fn execute(&self) -> Result<RulesInForce, SecretError> {
        let step = self.vault.step();
        Ok(match step.open()? {
            Some(document) => RulesInForce {
                saved: document.rules().iter().cloned().collect(),
                for_task: self.tasks.all(),
            },
            None => RulesInForce {
                saved: Vec::new(),
                for_task: Vec::new(),
            },
        })
    }
}

#[cfg(test)]
mod tests;
