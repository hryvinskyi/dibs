//! The signal that the one who asked is gone.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// Says, once and for good, that nobody waits for the answer any more. Its clones are the same signal:
/// one side withdraws, the other looks or waits.
#[derive(Debug, Clone, Default)]
pub struct Withdrawal(Arc<Signal>);

#[derive(Debug, Default)]
struct Signal {
    withdrawn: Mutex<bool>,
    changed: Condvar,
}

impl Withdrawal {
    /// Withdraws, and wakes everyone who waits for it.
    pub fn withdraw(&self) {
        *self
            .0
            .withdrawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = true;
        self.0.changed.notify_all();
    }

    /// Whether it was withdrawn.
    pub fn is_withdrawn(&self) -> bool {
        *self
            .0
            .withdrawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until it is withdrawn, at most for `limit`, and says whether it was.
    pub fn wait(&self, limit: Duration) -> bool {
        let withdrawn = self
            .0
            .withdrawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (withdrawn, _) = self
            .0
            .changed
            .wait_timeout_while(withdrawn, limit, |withdrawn| !*withdrawn)
            .unwrap_or_else(PoisonError::into_inner);
        *withdrawn
    }
}

#[cfg(test)]
mod tests;
