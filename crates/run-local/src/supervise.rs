//! Holding a command to its time, and ending it with everything it started.

use std::io;
use std::process::{Child, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use nix::sys::signal::Signal;

use crate::processes::{Descendants, send};

/// How often a running command is looked at.
const POLL: Duration = Duration::from_millis(50);

/// How often the processes it started are.
const LOOK: Duration = Duration::from_secs(2);

/// A flag nobody raises, for a command a person cannot stop.
pub(crate) static NEVER: AtomicBool = AtomicBool::new(false);

/// How a command ended.
#[derive(Debug)]
pub(crate) enum Ended {
    /// By itself.
    Exited(ExitStatus),
    /// Its time was up.
    OutOfTime,
    /// A person stopped it.
    Stopped,
}

/// How `child` ended. Unless it ends by itself within `time`, or before `stop` is raised, it is
/// asked to end, killed once `grace` has passed too, and every process it was seen to start is
/// killed with it.
pub(crate) fn follow(
    child: &mut Child,
    time: Duration,
    grace: Duration,
    stop: &AtomicBool,
) -> io::Result<Ended> {
    let id = i32::try_from(child.id()).map_err(io::Error::other)?;
    let mut descendants = Descendants::default();
    let started = Instant::now();
    let mut looked = started;
    while started.elapsed() < time && !stop.load(Ordering::Relaxed) {
        if let Some(status) = child.try_wait()? {
            return Ok(Ended::Exited(status));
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
    if stop.load(Ordering::Relaxed) {
        return Ok(Ended::Stopped);
    }
    Ok(Ended::OutOfTime)
}
