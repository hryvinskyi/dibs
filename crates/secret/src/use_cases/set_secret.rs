//! Setting the value of a secret.

use std::sync::Arc;

use super::journaling::{Book, Journaling};
use super::person::PersonDesk;
use super::task_rules::TaskRules;
use super::vault_desk::VaultDesk;
use super::{Dependencies, SecretError, draw};
use crate::model::{
    JournalEvent, JournalKey, OutputKey, SecretName, SecretValue, VaultDocument, VaultId,
};
use crate::ports::{
    Authenticator, OutputStore, OutputStoreError, Random, SecretAsk, SecretEntry, Withdrawal,
};

/// A value was stored.
#[derive(Debug)]
pub struct SecretStored {
    /// How many rules that named the secret ended, saved ones and those for a task.
    pub rules_ended: usize,
    /// Why outputs that were kept before may still lie where they were, for the host process's log. The
    /// key they were sealed under is gone from the vault, so none of them opens any more.
    pub outputs_left: Option<OutputStoreError>,
}

/// Stores a value the person types in the host process's window, new or in place of the one there.
///
/// Every rule that names the secret ends, and private output gets a fresh key. A vault can hold rules
/// and a key of another program's making, as long as it holds no value of the person's; so each rule
/// that covers a value must have been approved after that value was stored.
pub struct SetSecret {
    vault: Arc<VaultDesk>,
    person: Arc<PersonDesk>,
    tasks: Arc<TaskRules>,
    journal: Arc<Journaling>,
    outputs: Arc<dyn OutputStore>,
    entry: Arc<dyn SecretEntry>,
    authenticator: Arc<dyn Authenticator>,
    random: Arc<dyn Random>,
}

impl SetSecret {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            vault: deps.vault.clone(),
            person: deps.person.clone(),
            tasks: deps.tasks.clone(),
            journal: deps.journal.clone(),
            outputs: deps.outputs.clone(),
            entry: deps.secret_entry.clone(),
            authenticator: deps.authenticator.clone(),
            random: deps.random.clone(),
        }
    }

    /// Asks the person for the value of `name`, then to authenticate, and stores it. Without a vault it
    /// makes the first one.
    ///
    /// # Errors
    /// [`SecretError::Declined`], [`SecretError::Busy`], [`SecretError::Journal`] and
    /// [`SecretError::Random`], after which all is as it was; [`SecretError::Vault`], after which the
    /// value there before is still the secret's, though its rules for tasks may have ended.
    pub fn execute(
        &self,
        name: &SecretName,
        withdrawal: &Withdrawal,
    ) -> Result<SecretStored, SecretError> {
        // Kept to the end, so that what the next one is told of this secret is true.
        let turn = self.person.turn(withdrawal)?;
        let document = self.vault.step().open()?;
        let replaces = document.is_some_and(|document| document.value(name).is_some());
        let ask = SecretAsk { name, replaces };
        let value = turn.ask(|limit, withdrawal| self.entry.enter(&ask, limit, withdrawal))?;
        let reason = if replaces {
            format!("replace the value of the secret {name}")
        } else {
            format!("store a value as the new secret {name}")
        };
        turn.ask(|limit, withdrawal| self.authenticator.confirm(&reason, limit, withdrawal))?;
        self.store(name, value)
    }

    fn store(&self, name: &SecretName, value: SecretValue) -> Result<SecretStored, SecretError> {
        let step = self.vault.step();
        // A vault is made with its first secret and none is ever taken out, so an empty one is another
        // program's, which knows the key of its journal.
        let document = match step.open()? {
            Some(document) if document.names().len() > 0 => document,
            _ => self.first_vault()?,
        };
        let output_key = self.output_key()?;
        self.journal.write(
            &Book::of(&document),
            JournalEvent::SecretSet {
                secret: name.clone(),
            },
        )?;
        // The rules for tasks end first, so that none of them is ever in force over a value it was not
        // approved for. When the vault then fails, the person is asked once more than needed.
        let rules_ended = self.tasks.end_naming(name) + document.rules().naming(name).count();
        step.replace(&document.with_secret(name.clone(), value, output_key))?;
        Ok(SecretStored {
            rules_ended,
            outputs_left: self.outputs.forget_all().err(),
        })
    }

    fn first_vault(&self) -> Result<VaultDocument, SecretError> {
        Ok(VaultDocument::new(
            VaultId::from_bytes(*draw(&*self.random)?),
            JournalKey::from_bytes(*draw(&*self.random)?),
            self.output_key()?,
        ))
    }

    fn output_key(&self) -> Result<OutputKey, SecretError> {
        Ok(OutputKey::from_bytes(*draw(&*self.random)?))
    }
}

#[cfg(test)]
mod tests;
