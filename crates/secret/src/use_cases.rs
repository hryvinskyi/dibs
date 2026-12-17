//! What a request does: one use case for each kind of request, over the [`ports`](crate::ports).
//!
//! Requests come from programs that run arbitrary code, many at once and gone at any moment. Two locks
//! keep them apart, and [`Dependencies`] makes both, once for a host process:
//!
//! - **The person's turn.** One thing at a time is put to the person: a window together with its
//!   authentication. Five more wait.
//! - **The vault's step.** To open the vault, change the document and put it back is one step. It asks
//!   nobody and runs no program.
//!
//! Who holds a turn may take the step, and never the other way round. The rules for tasks and the
//! journal have locks of their own, which are taken last and within which none of the others is taken.
//!
//! What is written down comes first: a line of the journal is written before the step it records, and
//! when it cannot be, the step is not taken. When a step has two parts, the one that narrows what may
//! run comes first, so a fault between the two leaves less in force and never more.

mod check_use;
mod covering;
mod dependencies;
mod error;
mod journaling;
mod list_rules;
mod list_secrets;
mod open_output;
mod person;
mod read_journal;
mod revoke_rule;
mod run_with_secret;
mod set_secret;
mod summarise_item;
mod task_rules;
mod vault_desk;

#[cfg(test)]
pub(crate) mod testing;

pub use check_use::{Check, CheckUse};
pub use dependencies::{Dependencies, Ports};
pub use error::{Changed, SecretError};
pub use list_rules::{ListRules, RulesInForce};
pub use list_secrets::ListSecrets;
pub use open_output::OpenOutput;
pub use read_journal::ReadJournal;
pub use revoke_rule::RevokeRule;
pub use run_with_secret::{Ran, RanOutput, RunWithSecret};
pub use set_secret::{SecretStored, SetSecret};
pub use summarise_item::{JournalSummary, SummariseItem};

use zeroize::Zeroizing;

use crate::ports::{Random, RandomUnavailable};

/// That many random bytes, for a key or an id.
fn draw<const N: usize>(random: &dyn Random) -> Result<Zeroizing<[u8; N]>, RandomUnavailable> {
    let mut bytes = Zeroizing::new([0; N]);
    random.fill(&mut *bytes)?;
    Ok(bytes)
}
