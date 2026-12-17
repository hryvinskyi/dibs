//! Ending a rule.

use std::sync::Arc;

use super::journaling::{Book, Journaling};
use super::task_rules::TaskRules;
use super::vault_desk::VaultDesk;
use super::{Dependencies, SecretError};
use crate::model::{JournalEvent, OperationKey};

/// Ends a rule, saved, for a task, or both under the same key. It only narrows what may run, so it asks
/// the person nothing: whoever can reach the host process may do it. A program that runs already goes on.
pub struct RevokeRule {
    vault: Arc<VaultDesk>,
    tasks: Arc<TaskRules>,
    journal: Arc<Journaling>,
}

impl RevokeRule {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            vault: deps.vault.clone(),
            tasks: deps.tasks.clone(),
            journal: deps.journal.clone(),
        }
    }

    /// Ends the rule under `key`.
    ///
    /// # Errors
    /// [`SecretError::UnknownRule`] when there is none; [`SecretError::Journal`], and the rule stays;
    /// [`SecretError::Vault`], and a saved rule stays.
    pub fn execute(&self, key: OperationKey) -> Result<(), SecretError> {
        let step = self.vault.step();
        let document = step.open()?.ok_or(SecretError::UnknownRule(key))?;
        let saved = document.rules().get(key).cloned();
        let is_saved = saved.is_some();
        let rule = saved
            .or_else(|| {
                let mut for_task = self.tasks.all().into_iter().map(|(_, rule)| rule);
                for_task.find(|rule| rule.key() == key)
            })
            .ok_or(SecretError::UnknownRule(key))?;

        let secrets = rule.description().mappings.iter();
        self.journal.write(
            &Book::of(&document),
            JournalEvent::RuleRevoked {
                key,
                secrets: secrets.map(|(_, secret)| secret.clone()).collect(),
            },
        )?;
        self.tasks.end(key);
        if is_saved {
            step.replace(&document.without_rule(key))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
