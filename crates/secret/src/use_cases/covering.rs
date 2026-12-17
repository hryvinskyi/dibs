//! Whether a request is covered, and by what.

use std::sync::Arc;

use super::SecretError;
use super::journaling::Book;
use super::task_rules::TaskRules;
use super::vault_desk::VaultDesk;
use crate::model::{
    Authority, BoundUse, Permissions, ProcessId, ProcessIdentity, RunValues, UnknownSecret,
    UseRequest,
};
use crate::ports::{Binder, Processes, VaultError};

/// Finds the rule that covers a request. It writes nothing, asks nobody and starts nothing.
pub(super) struct Covering {
    vault: Arc<VaultDesk>,
    tasks: Arc<TaskRules>,
    binder: Arc<dyn Binder>,
    processes: Arc<dyn Processes>,
}

/// A request as one look found it. All of it can be out of date by the time the program starts.
pub(super) struct Prepared {
    /// Where to write down what becomes of it.
    pub(super) book: Book,
    pub(super) found: Found,
}

pub(super) enum Found {
    Covered(Box<Covered>),
    /// No rule covers the use, which has every argument fixed here.
    Open {
        bound: Box<BoundUse>,
        /// What its secrets are while the person decides.
        values: RunValues,
    },
}

/// A use that may start, and why.
pub(super) struct Covered {
    pub(super) bound: BoundUse,
    pub(super) ground: Ground,
}

/// What allows a use to start. It is looked at again right before the start.
pub(super) enum Ground {
    /// The person approved this one run, over these values.
    Once {
        permissions: Permissions,
        values: RunValues,
    },
    /// A rule in the vault under the key of the use.
    Saved,
    /// A rule under that key tied to this process.
    Task(ProcessIdentity),
}

impl Covering {
    pub(super) fn new(
        vault: Arc<VaultDesk>,
        tasks: Arc<TaskRules>,
        binder: Arc<dyn Binder>,
        processes: Arc<dyn Processes>,
    ) -> Self {
        Self {
            vault,
            tasks,
            binder,
            processes,
        }
    }

    /// The process the request names as the one that asks, when it really started `caller`. Any other
    /// is as good as none.
    pub(super) fn asker(
        &self,
        request: &UseRequest,
        caller: Option<ProcessId>,
    ) -> Option<ProcessIdentity> {
        // In this order. The caller runs already, so whoever is its ancestor by this number after the
        // look at who has it is the one that was looked at, and not a later process with that number.
        let asker = self.processes.identify(request.asker()?)?;
        self.processes
            .is_ancestor(asker.id, caller?)
            .then_some(asker)
    }

    /// Looks whether a rule covers `request`: a saved one, or one tied to `asker`.
    ///
    /// # Errors
    /// [`SecretError::UnknownSecret`] when one of its secrets was never set, also when there is no vault
    /// yet; [`SecretError::CannotBind`] when no rule covers it and it comes to no use the person could
    /// be asked about; [`SecretError::Vault`].
    pub(super) fn prepare(
        &self,
        request: &UseRequest,
        asker: Option<&ProcessIdentity>,
    ) -> Result<Prepared, SecretError> {
        let document = self.vault.step().open()?;
        let document = document.ok_or_else(|| {
            let mut secrets = request.mappings().iter();
            // Every request names a secret, so it is the first one that is told to be missing.
            secrets
                .next()
                .map_or(SecretError::Vault(VaultError::Absent), |(_, first)| {
                    UnknownSecret(first.clone()).into()
                })
        })?;
        let values = document.values_for(request.mappings())?;

        let saved = self
            .covered(request, document.rules())
            .map(|bound| (bound, Ground::Saved));
        let covered = saved.or_else(|| {
            let process = asker?;
            let bound = self.covered(request, &self.tasks.of(process))?;
            Some((bound, Ground::Task(process.clone())))
        });
        let found = match covered {
            Some((bound, ground)) => Found::Covered(Box::new(Covered { bound, ground })),
            None => Found::Open {
                bound: Box::new(self.binder.bind(request, &request.exact_shape())?),
                values,
            },
        };
        Ok(Prepared {
            book: Book::of(&document),
            found,
        })
    }

    /// The use `request` is under the first of `rules` that covers it. A rule it cannot be bound under,
    /// such as one whose bound file is gone, does not cover it, and that is no problem of the request.
    fn covered(&self, request: &UseRequest, rules: &Authority) -> Option<BoundUse> {
        rules.candidates(request).into_iter().find_map(|rule| {
            let bound = self.binder.bind(request, rule.shape()).ok()?;
            rule.covers(&bound).then_some(bound)
        })
    }
}

#[cfg(test)]
mod tests;
