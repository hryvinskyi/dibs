//! The two passes that talk to the tracker on a schedule, each holding its project while it runs
//! so that no two of the same pass run at once.

/// A pass that runs over a project on a schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrackerPass {
    /// The worker, which makes the writes the outbox holds.
    Worker,
    /// The ingest, which reads what changed in the tracker.
    Ingest,
}

impl TrackerPass {
    /// Every pass, in the order a status shows them.
    pub const ALL: [Self; 2] = [Self::Worker, Self::Ingest];

    /// The name the pass is stored and shown under.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Worker => "worker",
            Self::Ingest => "ingest",
        }
    }
}
