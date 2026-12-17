//! The system's own authentication of the person: Touch ID, their watch or their password.

mod answer;

use std::time::Duration;

use localauthentication::async_api::AsyncContextExt;
use localauthentication::{LAContext, LAPolicy};
use yw_secret::model::Declined;
use yw_secret::ports::{Authenticator, Withdrawal};

use crate::drawn::in_order;

/// How long the system has to answer once its prompt was taken away.
const PATIENCE: Duration = Duration::from_secs(5);

/// Asks for the owner of the machine, with a fresh context each time, so that no earlier success counts.
///
/// [`confirm`](Authenticator::confirm) waits in the thread that calls it, which is not the main one.
/// When the limit or a withdrawal comes first, it takes the prompt away and waits for the system to say
/// so. Should the system say nothing for five seconds, it returns all the same: the old prompt may then
/// still be open when the next one comes. What the person confirms in the old one counts for nothing.
#[derive(Debug, Clone, Copy)]
pub struct SystemAuthentication {
    interaction: bool,
}

impl Default for SystemAuthentication {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemAuthentication {
    /// The authentication that shows the system's prompt.
    pub const fn new() -> Self {
        Self { interaction: true }
    }
}

impl Authenticator for SystemAuthentication {
    fn confirm(
        &self,
        reason: &str,
        limit: Duration,
        withdrawal: &Withdrawal,
    ) -> Result<(), Declined> {
        if withdrawal.is_withdrawn() {
            return Err(Declined::Withdrawn);
        }
        let prompt = Prompt(LAContext::new().map_err(|_| Declined::Unavailable)?);
        prompt
            .0
            .set_interaction_not_allowed(!self.interaction)
            .map_err(|_| Declined::Unavailable)?;
        let answer = prompt
            .0
            .evaluate_policy_async(LAPolicy::DeviceOwnerAuthentication, &in_order(reason))
            .map_err(|_| Declined::Unavailable)?;
        answer::settle(answer, || prompt.close(), limit, PATIENCE, withdrawal)
    }
}

/// A context of the system. Dropping the library's leaves its prompt open, so this one closes it on
/// every way out.
struct Prompt(LAContext);

impl Prompt {
    fn close(&self) {
        // The one failure is a context that is gone, and its prompt with it.
        let _ = self.0.invalidate();
    }
}

impl Drop for Prompt {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests;
