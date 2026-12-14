//! The passes that talk to the tracker on a schedule, each holding its project while it runs
//! so that no two of the same pass run at once, and why a pass that reads the tracker stopped
//! before its end.

use time::OffsetDateTime;

/// A pass that runs over a project on a schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrackerPass {
    /// The worker, which makes the writes the outbox holds.
    Worker,
    /// The ingest, which reads what changed in the tracker.
    Ingest,
    /// The forge, which reads the pull requests of the tracker's repositories.
    Forge,
}

impl TrackerPass {
    /// Every pass, in the order a status shows them.
    pub const ALL: [Self; 3] = [Self::Worker, Self::Ingest, Self::Forge];

    /// The name the pass is stored and shown under.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Worker => "worker",
            Self::Ingest => "ingest",
            Self::Forge => "forge",
        }
    }
}

/// Why a pass that reads the tracker stopped before its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopReason {
    /// The project's reader has no token yw can use: none is stored, the tracker refused it, or
    /// it cannot be read.
    NoReaderToken,
    /// The reader's token has too little of its allowance left to go on reading.
    ReaderAllowance,
}

impl StopReason {
    /// Every reason.
    pub const ALL: [Self; 2] = [Self::NoReaderToken, Self::ReaderAllowance];

    /// The name the reason is stored and shown under.
    pub const fn key(self) -> &'static str {
        match self {
            Self::NoReaderToken => "no_reader_token",
            Self::ReaderAllowance => "reader_allowance",
        }
    }

    /// The reason stored under `key`.
    pub fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.key() == key)
    }
}

/// How a pass that reads the tracker stopped before its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassStop {
    /// Why.
    pub reason: StopReason,
    /// When.
    pub at: OffsetDateTime,
    /// The step the next pass starts from; `None` when it starts from the first.
    pub resume_at: Option<String>,
}
