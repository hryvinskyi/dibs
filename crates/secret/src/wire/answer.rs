//! What the host process answers.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::output::ReturnedOutput;
use crate::model::{
    AbsolutePath, ChainState, Ended, Fixed, ItemLabel, ItemSummary, JournalEntry, Mappings,
    OperationKey, Permissions, ProcessId, Rule, RunId, SecretName,
};

/// An answer. None of them has a field for a secret's value: the one who asked is the one it is kept
/// from. [`Run`](Self::Run) may hold what a program wrote, and the values are taken out of that first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// To a hello of the same version.
    Hello {
        /// The version of the protocol the host process speaks.
        protocol: u32,
    },
    /// The names of the secrets, in order.
    Secrets {
        /// The names.
        names: Vec<SecretName>,
    },
    /// A value was stored.
    Set {
        /// How many rules that named the secret ended, saved ones and those for a task.
        rules_ended: usize,
    },
    /// What a run would meet.
    Check(CheckAnswer),
    /// A program ran to its end.
    Run(RunAnswer),
    /// The rules in force.
    Rules {
        /// The rules.
        rules: Vec<RuleLine>,
    },
    /// The rule ended.
    Revoked,
    /// The journal.
    Log(LogAnswer),
    /// What happened for one work item.
    Summary(SummaryAnswer),
    /// The output was shown to the person. Nothing of it is here.
    OutputShown,
    /// The request was not done.
    Failed(Problem),
}

/// What a run would meet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckAnswer {
    /// A rule covers it.
    RunsUnasked {
        /// The rule's key.
        key: OperationKey,
    },
    /// The person would be asked.
    WouldAsk,
    /// It could not run.
    CannotRun(Problem),
}

/// What came of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAnswer {
    /// The run, to open its private output by.
    pub run: RunId,
    /// How the program ended.
    pub ended: Ended,
    /// What became of what it wrote.
    pub output: RunOutput,
}

/// What became of a program's output. One that is private is told of in a word and nothing more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunOutput {
    /// The person allowed it to be returned, and the values are taken out of it.
    Returned(ReturnedOutput),
    /// It is kept for the person to open in the host process's window.
    Private,
    /// It was to be kept for the person and is lost: there is nothing to open. Why, only the host
    /// process's own log says.
    PrivateLost,
}

/// A rule as it is listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleLine {
    /// Its key, to end it by.
    pub key: OperationKey,
    /// The real path of the program.
    pub program: AbsolutePath,
    /// The fixed arguments as given.
    pub arguments: Vec<String>,
    /// Whether any others may follow them.
    pub more_may_follow: bool,
    /// The real path of the folder.
    pub folder: AbsolutePath,
    /// The real paths of the bound files.
    pub bound: Vec<AbsolutePath>,
    /// Which variable carries which secret.
    pub mappings: Mappings,
    /// What it permits.
    pub permissions: Permissions,
    /// When it was approved.
    #[serde(with = "time::serde::rfc3339")]
    pub saved_at: OffsetDateTime,
    /// The process it ends with, for a rule that is kept for a task only.
    pub for_task: Option<ProcessId>,
}

impl RuleLine {
    /// The line of a rule the vault keeps.
    pub fn saved(rule: &Rule) -> Self {
        let description = rule.description();
        Self {
            key: rule.key(),
            program: description.program.clone(),
            arguments: description.arguments.clone(),
            more_may_follow: rule.shape().fixed != Fixed::All,
            folder: description.folder.clone(),
            bound: rule.shape().bound.iter().cloned().collect(),
            mappings: description.mappings.clone(),
            permissions: rule.permissions(),
            saved_at: rule.saved_at(),
            for_task: None,
        }
    }

    /// The line of a rule that ends with `process`.
    pub fn for_task(rule: &Rule, process: ProcessId) -> Self {
        Self {
            for_task: Some(process),
            ..Self::saved(rule)
        }
    }
}

/// The journal, its newest entries last. They are the model's own, which have no room for an argument,
/// a path, a host or a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogAnswer {
    /// The entries the journal's key proves.
    pub entries: Vec<JournalEntry>,
    /// How many older entries are not among them, since a message has a limit and the journal has none.
    pub left_out: u64,
    /// Whether the whole journal holds, the entries left out among it.
    pub chain: ChainState,
}

/// What happened for one work item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryAnswer {
    /// The item, as it was asked for.
    pub item: ItemLabel,
    /// The counts and the operations.
    pub summary: ItemSummary,
    /// Whether the journal they were read from holds. Where it does not, what comes after the first
    /// line that does not hold is not counted.
    pub chain: ChainState,
}

/// Why a request was not done: a stable code for a program, and an English sentence for a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// The code.
    pub code: ErrorCode,
    /// The sentence. It repeats nothing of the system's own errors.
    pub message: String,
}

/// The codes of [`Problem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The person refused, closed the window or did not authenticate.
    Refused,
    /// Nobody answered in time.
    TimedOut,
    /// The one who asked was gone.
    Withdrawn,
    /// The person could not be asked.
    PersonUnavailable,
    /// Too many others wait for the person.
    Busy,
    /// There is no secret of that name.
    UnknownSecret,
    /// There is no rule under that key.
    UnknownRule,
    /// There is no output of that run any more, or there never was.
    UnknownOutput,
    /// There is an output of that run, and it does not open: it is damaged, or it was sealed before a
    /// secret was set.
    UnreadableOutput,
    /// The request cannot be bound to files.
    CannotBind,
    /// A file changed between the approval and the start.
    Changed,
    /// The program did not start.
    NotStarted,
    /// The vault's items are there, and which one is the vault is not known.
    VaultLost,
    /// The keychain is locked.
    VaultLocked,
    /// The system refused access to the vault.
    VaultRefused,
    /// The vault holds no document this build reads.
    VaultDamaged,
    /// The vault could not be reached.
    VaultUnavailable,
    /// The journal could not be written or read, so the step it records was not done.
    JournalUnavailable,
    /// The message was not one of this protocol.
    Malformed,
    /// The message was longer than the limit.
    TooLong,
    /// The host process speaks another version of the protocol.
    OtherProtocol,
    /// The host process failed. Its own log says how.
    Internal,
}
