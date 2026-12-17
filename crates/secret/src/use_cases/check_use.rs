//! Telling whether a use would run unasked.

use std::sync::Arc;

use super::covering::{Covering, Found};
use super::{Dependencies, SecretError};
use crate::model::{OperationKey, ProcessId, UseRequest};

/// What a run would meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// A rule covers it.
    RunsUnasked {
        /// The rule's key.
        key: OperationKey,
    },
    /// The person would be asked.
    WouldAsk,
}

/// Says what a run of a use would meet now. It runs nothing, asks nobody and writes nothing down, and
/// it promises nothing: a run looks for itself.
pub struct CheckUse {
    covering: Arc<Covering>,
}

impl CheckUse {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            covering: deps.covering.clone(),
        }
    }

    /// Looks at `request` as a run from the process `caller` would.
    ///
    /// # Errors
    /// Why it could not run: [`SecretError::UnknownSecret`], [`SecretError::CannotBind`] or
    /// [`SecretError::Vault`].
    pub fn execute(
        &self,
        request: &UseRequest,
        caller: Option<ProcessId>,
    ) -> Result<Check, SecretError> {
        let asker = self.covering.asker(request, caller);
        let prepared = self.covering.prepare(request, asker.as_ref())?;
        Ok(match prepared.found {
            Found::Covered(covered) => Check::RunsUnasked {
                key: covered.bound.key(),
            },
            Found::Open { .. } => Check::WouldAsk,
        })
    }
}

#[cfg(test)]
mod tests;
