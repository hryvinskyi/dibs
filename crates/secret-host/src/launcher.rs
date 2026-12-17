//! Starting a program with the values it was approved for.

mod folder;
mod prepared;
mod running;

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use yw_secret::model::Outcome;
use yw_secret::ports::{LaunchError, LaunchOrder, Launcher, Random};

use crate::files::SEARCH_PATH;
use crate::handover::{Handover, give_values};
use crate::{Account, HostError, Places};

use folder::RunFolder;
use prepared::Prepared;
use running::Running;

/// The language every program is started with.
const LANGUAGE: &str = "en_US.UTF-8";

/// Runs programs, each with private folders that are deleted when the run ends.
///
/// **What runs.** The program is started by its real path and gets that as its own name. Of what this
/// user's programs could change, a copy is run: the program or its interpreter, and the file of each
/// fixed argument, whose path then stands in place of the argument. A script is handed to its
/// interpreter through a pipe and has no path, so nobody can change it while it runs; it sees a name
/// such as `/dev/fd/4` or `-` as its own and finds no files beside itself. What nobody can change runs
/// where it is. Files that were bound beside them are checked and stay where they are. All of them, and
/// every copy, are read again right before the start, and nothing starts when one is not what was bound.
///
/// **What can still happen between that check and the end of a run.** A program of the same user can
/// write to the copy of a program or of an argument's file, or exchange a bound file, before the program
/// opens it. A script has no such moment.
///
/// **What the program is given.** `HOME`, `USER`, `LOGNAME`, `SHELL`, `PATH`, `LANG`, `TMPDIR` and
/// `xcrun_nocache`, its values, an empty standard input and no other descriptor. It leads a process group
/// of its own.
///
/// **Why `xcrun_nocache`.** `/usr/bin/python3`, `/usr/bin/git` and others on macOS only look up the real
/// program and start it. They read where it is from a file that every program of the user can write, and
/// nothing here could check what they start. With that variable they ask the system each time.
pub struct PrivateRuns {
    places: Places,
    account: Account,
    random: Arc<dyn Random>,
    turn: Mutex<()>,
}

impl PrivateRuns {
    /// Runs programs as `account`, with their folders in `places`, named by `random`.
    pub fn new(places: Places, account: Account, random: Arc<dyn Random>) -> Self {
        Self {
            places,
            account,
            random,
            turn: Mutex::new(()),
        }
    }

    /// Deletes what the runs of an earlier process left. The one host process does this before its
    /// first run: the folders of one that goes on would be deleted too.
    ///
    /// # Errors
    /// [`HostError`] when the places cannot be opened, or for the first thing that could not be deleted.
    /// The others are gone then.
    pub fn clear(&self) -> Result<(), HostError> {
        folder::clear(&self.places.open_runs()?)
    }

    /// Waits until no other program is being started, so that none has its turn between the last look at
    /// the files of this one and its start. It guards no data, so one that a failed thread left is as
    /// good as any.
    fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts what was prepared, with nothing between the last look at the files and the start.
    fn start(
        &self,
        prepared: Prepared,
        folder: &RunFolder,
        order: &LaunchOrder<'_>,
    ) -> Result<Running, LaunchError> {
        let _turn = self.turn();
        if order.withdrawal.is_withdrawn() {
            return Err(LaunchError::Withdrawn);
        }
        let mut given = Handover::default();
        for (name, value) in [
            ("HOME", self.account.home().as_os_str()),
            ("USER", self.account.name().as_ref()),
            ("LOGNAME", self.account.name().as_ref()),
            ("SHELL", self.account.shell().as_os_str()),
            ("PATH", SEARCH_PATH.as_ref()),
            ("LANG", LANGUAGE.as_ref()),
            ("TMPDIR", folder.temporary().as_os_str()),
            ("xcrun_nocache", "1".as_ref()),
        ] {
            given.variable(name, value);
        }
        give_values(order.values, order.permissions.delivery, &mut given).map_err(not_started)?;
        let (start, files) = prepared.into_start(given).map_err(not_started)?;
        files.check()?;
        start.spawn().map_err(not_started)
    }
}

impl fmt::Debug for PrivateRuns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PrivateRuns")
            .field("places", &self.places)
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

impl Launcher for PrivateRuns {
    fn launch(&self, order: &LaunchOrder<'_>) -> Result<Outcome, LaunchError> {
        let mut folder = RunFolder::make(&self.places, &*self.random)?;
        let prepared = Prepared::copy(order.bound, &mut folder)?;
        let running = self.start(prepared, &folder, order)?;
        Ok(running.follow(order.withdrawal))
    }
}

fn not_started(error: impl std::error::Error + Send + Sync + 'static) -> LaunchError {
    LaunchError::NotStarted(Box::new(error))
}
