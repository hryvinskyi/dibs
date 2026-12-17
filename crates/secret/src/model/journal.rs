//! What the journal records, and what is read out of it for one work item.

mod chain;

pub use chain::{ChainState, JournalEnd, JournalReading, UnwritableEntry};

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::approval::{Declined, Scope};
use super::bound::BoundUse;
use super::key::OperationKey;
use super::names::SecretName;
use super::request::ItemLabel;
use super::run::{Ended, RunId};

/// The use an event is about, with what the journal keeps of it. The program, its arguments, the
/// folder and the files are not among it: they can name hosts and people, and the key stands for them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournaledUse {
    /// The run it was asked for. It is the same in every event of one request.
    pub run: RunId,
    /// The key of the operation.
    pub key: OperationKey,
    /// The secrets it is given.
    pub secrets: BTreeSet<SecretName>,
    /// The work item the asker named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemLabel>,
}

impl JournaledUse {
    /// What is kept of `bound`, asked for as `run` and for `item`.
    pub fn of(bound: &BoundUse, run: RunId, item: Option<ItemLabel>) -> Self {
        Self {
            run,
            key: bound.key(),
            secrets: bound
                .mappings()
                .iter()
                .map(|(_, secret)| secret.clone())
                .collect(),
            item,
        }
    }
}

/// Why a use was refused, or why its program did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyNot {
    /// The person refused, closed the window or did not authenticate.
    Refused,
    /// Nobody answered in time.
    TimedOut,
    /// The one who asked was gone.
    Withdrawn,
    /// The person could not be asked.
    PersonUnavailable,
    /// Too many others waited for the person.
    Busy,
    /// What was approved is not there any more as it was: a file, a value or the rule.
    Changed,
    /// The values could not be read from the vault.
    VaultUnavailable,
    /// The system did not start the program.
    NotStarted,
}

impl From<Declined> for WhyNot {
    fn from(declined: Declined) -> Self {
        match declined {
            Declined::Refused => Self::Refused,
            Declined::TimedOut => Self::TimedOut,
            Declined::Withdrawn => Self::Withdrawn,
            Declined::Unavailable => Self::PersonUnavailable,
        }
    }
}

/// How a run that was about to start came to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunEnd {
    /// The program ran and ended so.
    Program(Ended),
    /// The program did not start.
    NotStarted(WhyNot),
}

/// What happened. No event has room for an argument, a path, a host or a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JournalEvent {
    /// The person was asked.
    Asked(JournaledUse),
    /// The person approved the use and authenticated.
    Approved {
        /// The use.
        #[serde(flatten)]
        used: JournaledUse,
        /// How long the approval lasts.
        scope: Scope,
    },
    /// The use was refused.
    Refused {
        /// The use.
        #[serde(flatten)]
        used: JournaledUse,
        /// Why.
        why: WhyNot,
    },
    /// The program was about to start.
    Starting(JournaledUse),
    /// The run was over.
    Ended {
        /// The use.
        #[serde(flatten)]
        used: JournaledUse,
        /// How it ended.
        how: RunEnd,
    },
    /// The rule for the use was kept.
    RuleSaved(JournaledUse),
    /// A rule was revoked.
    RuleRevoked {
        /// Its key.
        key: OperationKey,
        /// The secrets it named.
        secrets: BTreeSet<SecretName>,
    },
    /// A value was set, new or in place of another.
    SecretSet {
        /// The secret's name.
        secret: SecretName,
    },
    /// The private output of a run was shown to the person.
    OutputOpened {
        /// The run.
        run: RunId,
    },
}

/// The kinds of [`JournalEvent`], to count them by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalKind {
    /// The person was asked.
    Asked,
    /// The person approved a use and authenticated.
    Approved,
    /// A use was refused.
    Refused,
    /// A program was about to start.
    Starting,
    /// A run was over.
    Ended,
    /// A rule was saved.
    RuleSaved,
    /// A rule was revoked.
    RuleRevoked,
    /// A value was set.
    SecretSet,
    /// Private output was shown.
    OutputOpened,
}

impl JournalEvent {
    /// Its kind, and the use it is about when it is about one.
    fn parts(&self) -> (JournalKind, Option<&JournaledUse>) {
        match self {
            Self::Asked(used) => (JournalKind::Asked, Some(used)),
            Self::Approved { used, .. } => (JournalKind::Approved, Some(used)),
            Self::Refused { used, .. } => (JournalKind::Refused, Some(used)),
            Self::Starting(used) => (JournalKind::Starting, Some(used)),
            Self::Ended { used, .. } => (JournalKind::Ended, Some(used)),
            Self::RuleSaved(used) => (JournalKind::RuleSaved, Some(used)),
            Self::RuleRevoked { .. } => (JournalKind::RuleRevoked, None),
            Self::SecretSet { .. } => (JournalKind::SecretSet, None),
            Self::OutputOpened { .. } => (JournalKind::OutputOpened, None),
        }
    }

    /// Its kind.
    pub fn kind(&self) -> JournalKind {
        self.parts().0
    }

    /// The use it is about, when it is about one.
    pub fn used(&self) -> Option<&JournaledUse> {
        self.parts().1
    }
}

/// One entry of the journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// What.
    #[serde(flatten)]
    pub event: JournalEvent,
}

/// What happened for one work item. It is made to be handed on as evidence, so nothing in it is text:
/// it has no room for the name of a secret, a host, a path or an argument.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ItemSummary {
    /// How many entries there are of each kind.
    pub counts: BTreeMap<JournalKind, u64>,
    /// The operations, each once.
    pub keys: BTreeSet<OperationKey>,
}

impl ItemSummary {
    /// The summary of the entries that name `item`. Give it those a [`JournalReading`] holds, which the
    /// journal's key proves.
    pub fn of<'a>(entries: impl IntoIterator<Item = &'a JournalEntry>, item: &ItemLabel) -> Self {
        let mut summary = Self::default();
        for JournalEntry { event, .. } in entries {
            let (kind, used) = event.parts();
            if let Some(used) = used.filter(|used| used.item.as_ref() == Some(item)) {
                *summary.counts.entry(kind).or_default() += 1;
                summary.keys.insert(used.key);
            }
        }
        summary
    }
}

#[cfg(test)]
mod tests;
