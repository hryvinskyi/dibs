//! Waiting for a window's answer, apart from AppKit.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use yw_secret::model::Declined;
use yw_secret::ports::Withdrawal;

/// How often a withdrawal is looked for, and how long a closing has to work before it is tried again.
const STEP: Duration = Duration::from_millis(50);

/// Where a window is between being asked for and being gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Waiting,
    Open,
    Gone,
    CalledOff,
}

/// The turn of one window on the main thread, shared by that thread and the one that waits.
#[derive(Debug)]
pub(super) struct Turn(Mutex<State>);

impl Turn {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(State::Waiting))
    }

    /// Whether the window may open now. One that was called off does not.
    pub(super) fn begin(&self) -> bool {
        self.leave_waiting_for(State::Open) == State::Open
    }

    /// Whether the window is the one that is open now. A closing is meant for no other.
    pub(super) fn is_open(&self) -> bool {
        *self.state() == State::Open
    }

    /// Says that the window is gone.
    pub(super) fn end(&self) {
        *self.state() = State::Gone;
    }

    /// Whether the window will never open. One that is open already has to be closed.
    fn call_off(&self) -> bool {
        self.leave_waiting_for(State::CalledOff) == State::CalledOff
    }

    fn leave_waiting_for(&self, next: State) -> State {
        let mut state = self.state();
        if *state == State::Waiting {
            *state = next;
        }
        *state
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Waits for the answer of the window of `turn`. When `limit` is over or the one who asked withdrew
/// first, it has the window closed, again and again until it is gone.
///
/// # Errors
/// What ended it, when the limit or a withdrawal came before the answer was looked at.
/// [`Declined::Unavailable`] when no answer can come.
pub(super) fn wait<R>(
    answer: &Receiver<R>,
    turn: &Turn,
    close: impl Fn(),
    limit: Duration,
    withdrawal: &Withdrawal,
) -> Result<R, Declined> {
    let asked = Instant::now();
    let declined = loop {
        let left = limit.saturating_sub(asked.elapsed());
        let received = answer.recv_timeout(left.min(STEP));
        // Looked at after the answer, so that one that came in the same moment does not count.
        let over = if withdrawal.is_withdrawn() {
            Some(Declined::Withdrawn)
        } else if asked.elapsed() >= limit {
            Some(Declined::TimedOut)
        } else {
            None
        };
        match (received, over) {
            (Ok(given), None) => return Ok(given),
            (Ok(_), Some(declined)) => return Err(declined),
            (Err(RecvTimeoutError::Disconnected), _) => return Err(Declined::Unavailable),
            (Err(RecvTimeoutError::Timeout), Some(declined)) => break declined,
            (Err(RecvTimeoutError::Timeout), None) => {}
        }
    };
    if !turn.call_off() {
        loop {
            close();
            if !matches!(answer.recv_timeout(STEP), Err(RecvTimeoutError::Timeout)) {
                break;
            }
        }
    }
    Err(declined)
}

#[cfg(test)]
mod tests;
