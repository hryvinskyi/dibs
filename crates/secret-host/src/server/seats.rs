//! The connections that are open. Any program of the user can open them without end, so there are only
//! so many seats, and none is kept by only sitting there.

use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How many connections are open at once.
const SEATS: usize = 32;

/// How many of them may be for long work. Six more can wait for the person, so some are always left for
/// the short requests a person makes by hand.
const LONG: usize = 24;

/// How much a request takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Work {
    /// It is done at once, or waits for nobody but the person.
    Short,
    /// It can go on for any time.
    Long,
}

/// All seats of one host process.
#[derive(Debug, Default)]
pub(crate) struct Seats {
    state: Mutex<State>,
    left: Condvar,
}

#[derive(Debug, Default)]
struct State {
    /// In the order they came.
    taken: Vec<Taken>,
    next: u64,
    closed: bool,
}

#[derive(Debug)]
struct Taken {
    number: u64,
    stream: Arc<UnixStream>,
    /// None as long as it has not asked for anything.
    work: Option<Work>,
}

/// The seat of one connection, free again when this is dropped.
#[derive(Debug)]
pub(crate) struct Seat {
    seats: Arc<Seats>,
    number: u64,
}

impl Seats {
    /// A seat for `stream`. When all are taken, the connection that came first of those that have asked
    /// for nothing yet is ended for it; when there is none of those, there is no seat.
    pub(crate) fn take(self: &Arc<Self>, stream: &Arc<UnixStream>) -> Option<Seat> {
        let mut state = self.state();
        if state.closed {
            return None;
        }
        if state.taken.len() >= SEATS {
            let idle = state.taken.iter().position(|taken| taken.work.is_none())?;
            let idle = state.taken.remove(idle);
            let _ = idle.stream.shutdown(Shutdown::Both);
        }
        let number = state.next;
        state.next += 1;
        state.taken.push(Taken {
            number,
            stream: stream.clone(),
            work: None,
        });
        Some(Seat {
            seats: self.clone(),
            number,
        })
    }

    /// Lets nobody in any more, tells those who are there that it is over, as if the other end had gone,
    /// and waits until they left, at most for `limit`. Says whether they did.
    pub(crate) fn close(&self, limit: Duration) -> bool {
        let mut state = self.state();
        state.closed = true;
        for taken in &state.taken {
            let _ = taken.stream.shutdown(Shutdown::Read);
        }
        let (state, _) = self
            .left
            .wait_timeout_while(state, limit, |state| !state.taken.is_empty())
            .unwrap_or_else(PoisonError::into_inner);
        state.taken.is_empty()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Seat {
    /// Keeps the seat for `work` until it is done. Not when the seat went to another one, when there is
    /// as much long work already as there may be, or when it is all over.
    pub(crate) fn begin(&self, work: &Work) -> bool {
        let mut state = self.seats.state();
        let long = |taken: &&Taken| taken.work == Some(Work::Long);
        if state.closed || (*work == Work::Long && state.taken.iter().filter(long).count() >= LONG)
        {
            return false;
        }
        let number = self.number;
        let own = state.taken.iter_mut().find(|taken| taken.number == number);
        own.map(|taken| taken.work = Some(*work)).is_some()
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let number = self.number;
        let mut state = self.seats.state();
        state.taken.retain(|taken| taken.number != number);
        drop(state);
        self.seats.left.notify_all();
    }
}

#[cfg(test)]
mod tests;
