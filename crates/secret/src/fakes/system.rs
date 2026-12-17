//! Processes, a clock and random numbers a test is in charge of.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use time::{Duration, OffsetDateTime};

use super::locked;
use crate::model::{ProcessId, ProcessIdentity};
use crate::ports::{Clock, Processes, Random, RandomUnavailable};

/// A clock that stands still until moved.
#[derive(Debug)]
pub struct FixedClock {
    now: Mutex<OffsetDateTime>,
}

impl FixedClock {
    /// A clock showing `at`.
    pub fn new(at: OffsetDateTime) -> Self {
        Self {
            now: Mutex::new(at),
        }
    }

    /// Moves the time forward.
    pub fn advance(&self, by: Duration) {
        *locked(&self.now) += by;
    }
}

impl Clock for FixedClock {
    fn now(&self) -> OffsetDateTime {
        *locked(&self.now)
    }
}

/// Predictable bytes, never the same twice: each draw is filled with the bytes of its number, over and
/// over. It can be told to fail.
#[derive(Debug, Default)]
pub struct CountingRandom {
    drawn: AtomicU64,
    failing: AtomicBool,
}

impl CountingRandom {
    /// Makes every draw from now on fail, or work again.
    pub fn set_failing(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }
}

impl Random for CountingRandom {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(RandomUnavailable);
        }
        let number = self.drawn.fetch_add(1, Ordering::SeqCst) + 1;
        for (byte, value) in bytes.iter_mut().zip(number.to_le_bytes().iter().cycle()) {
            *byte = *value;
        }
        Ok(())
    }
}

/// A table of processes. One that ended is gone from it, and its number can be given to another.
#[derive(Debug, Default)]
pub struct FakeProcesses {
    running: Mutex<BTreeMap<ProcessId, Running>>,
}

#[derive(Debug)]
struct Running {
    identity: ProcessIdentity,
    parent: Option<ProcessId>,
}

impl FakeProcesses {
    /// Starts a process under `parent`, or under one that is not in the table.
    pub fn start(&self, identity: ProcessIdentity, parent: Option<ProcessId>) {
        locked(&self.running).insert(identity.id, Running { identity, parent });
    }

    /// Ends a process. Those it started go on without a parent.
    pub fn end(&self, process: ProcessId) {
        let mut running = locked(&self.running);
        running.remove(&process);
        for child in running.values_mut() {
            if child.parent == Some(process) {
                child.parent = None;
            }
        }
    }
}

impl Processes for FakeProcesses {
    fn is_ancestor(&self, ancestor: ProcessId, process: ProcessId) -> bool {
        let running = locked(&self.running);
        let parent = |process: &ProcessId| running.get(process)?.parent;
        // No chain is longer than the table, whatever the test put into it.
        std::iter::successors(parent(&process), parent)
            .take(running.len())
            .any(|above| above == ancestor)
    }

    fn identify(&self, process: ProcessId) -> Option<ProcessIdentity> {
        locked(&self.running)
            .get(&process)
            .map(|running| running.identity.clone())
    }
}
