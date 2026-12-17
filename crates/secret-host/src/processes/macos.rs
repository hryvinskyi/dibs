//! What the kernel of macOS says of a process.

use std::path::PathBuf;

use libproc::bsd_info::BSDInfo;
use libproc::proc_pid::{pidinfo, pidpath};
use time::{Duration, OffsetDateTime};

use yw_secret::model::ProcessId;

#[derive(Debug, Default)]
pub(super) struct Kernel;

/// A process that runs.
pub(super) struct Seen {
    /// The number of its parent.
    pub(super) parent: u32,
    /// When it started, to the microsecond.
    pub(super) started: OffsetDateTime,
}

impl Kernel {
    /// The process of this number, when it runs and is this user's.
    pub(super) fn look(&self, process: ProcessId) -> Option<Seen> {
        let found = pidinfo::<BSDInfo>(number(process)?, 0).ok()?;
        let seconds = i64::try_from(found.pbi_start_tvsec).ok()?;
        let microseconds = i64::try_from(found.pbi_start_tvusec).ok()?;
        let started = OffsetDateTime::from_unix_timestamp(seconds)
            .ok()?
            .checked_add(Duration::microseconds(microseconds))?;
        Some(Seen {
            parent: found.pbi_ppid,
            started,
        })
    }

    /// The real path of the program it runs.
    pub(super) fn program(&self, process: ProcessId) -> Option<PathBuf> {
        pidpath(number(process)?).ok().map(PathBuf::from)
    }
}

fn number(process: ProcessId) -> Option<i32> {
    i32::try_from(process.get()).ok()
}
