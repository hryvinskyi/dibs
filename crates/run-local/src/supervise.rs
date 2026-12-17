//! Holding a command to its time, and ending it with everything it started.

use std::io;
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};

use nix::sys::signal::Signal;

use crate::processes::{Descendants, send};

/// How often a running command is looked at.
const POLL: Duration = Duration::from_millis(50);

/// How often the processes it started are.
const LOOK: Duration = Duration::from_secs(2);

/// The status of `child` once it ends within `time`. None when it did not: it was asked to end,
/// killed once `grace` had passed too, and every process it was seen to start was killed with it.
pub(crate) fn follow(
    child: &mut Child,
    time: Duration,
    grace: Duration,
) -> io::Result<Option<ExitStatus>> {
    let id = i32::try_from(child.id()).map_err(io::Error::other)?;
    let mut descendants = Descendants::default();
    let started = Instant::now();
    let mut looked = started;
    while started.elapsed() < time {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if looked.elapsed() >= LOOK {
            descendants.look(id);
            looked = Instant::now();
        }
        std::thread::sleep(POLL);
    }
    descendants.look(id);
    send(id, Signal::SIGTERM);
    let asked = Instant::now();
    while child.try_wait()?.is_none() {
        if asked.elapsed() >= grace {
            descendants.look(id);
            child.kill()?;
            child.wait()?;
            break;
        }
        std::thread::sleep(POLL);
    }
    descendants.kill();
    Ok(None)
}
