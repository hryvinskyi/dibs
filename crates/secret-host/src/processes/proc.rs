//! What `/proc` says of a process.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use nix::unistd::{SysconfVar, sysconf};
use procfs_core::FromRead;
use procfs_core::process::Stat;
use time::{Duration, OffsetDateTime};

use yw_secret::model::ProcessId;

/// A process's start is told in ticks since the machine started, and the time of that moves with every
/// correction of the clock. It is read once, so that a process that is asked about twice has one start.
#[derive(Debug)]
pub(super) struct Kernel {
    clock: Option<Clock>,
}

#[derive(Debug)]
struct Clock {
    machine_started: OffsetDateTime,
    ticks_per_second: i32,
}

/// A process that runs.
pub(super) struct Seen {
    /// The number of its parent.
    pub(super) parent: u32,
    /// When it started, to the tick, which is a hundredth of a second almost everywhere.
    pub(super) started: OffsetDateTime,
}

impl Default for Kernel {
    fn default() -> Self {
        Self {
            clock: Clock::read(),
        }
    }
}

impl Kernel {
    /// The process of this number, when it runs.
    pub(super) fn look(&self, process: ProcessId) -> Option<Seen> {
        let found = Stat::from_file(directory(process).join("stat")).ok()?;
        // It ended, and its parent has not asked for its status.
        if matches!(found.state, 'Z' | 'X' | 'x') {
            return None;
        }
        Some(Seen {
            parent: u32::try_from(found.ppid).ok()?,
            started: self.clock.as_ref()?.at(found.starttime)?,
        })
    }

    /// The real path of the program it runs, while that file is there. Of one that is gone the link
    /// still names a path, where nothing or another file stands; the link itself leads to the file that
    /// runs in either case.
    pub(super) fn program(&self, process: ProcessId) -> Option<PathBuf> {
        let link = directory(process).join("exe");
        let path = fs::read_link(&link).ok()?;
        let runs = fs::metadata(&link).ok()?;
        let named = fs::symlink_metadata(&path).ok()?;
        (runs.dev() == named.dev() && runs.ino() == named.ino()).then_some(path)
    }
}

impl Clock {
    fn read() -> Option<Self> {
        let seconds = fs::read_to_string("/proc/stat")
            .ok()?
            .lines()
            .find_map(|line| line.strip_prefix("btime "))?
            .parse()
            .ok()?;
        Some(Self {
            machine_started: OffsetDateTime::from_unix_timestamp(seconds).ok()?,
            ticks_per_second: sysconf(SysconfVar::CLK_TCK)
                .ok()??
                .try_into()
                .ok()
                .filter(|ticks| *ticks > 0)?,
        })
    }

    fn at(&self, ticks: u64) -> Option<OffsetDateTime> {
        let ticks = i64::try_from(ticks).ok()?;
        let in_a_second = i64::from(self.ticks_per_second);
        let whole = Duration::seconds(ticks / in_a_second);
        let rest = Duration::seconds(ticks % in_a_second) / self.ticks_per_second;
        self.machine_started.checked_add(whole + rest)
    }
}

fn directory(process: ProcessId) -> PathBuf {
    Path::new("/proc").join(process.get().to_string())
}
