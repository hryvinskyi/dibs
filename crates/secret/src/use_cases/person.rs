//! The person at the machine, to whom one thing at a time is put.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use super::SecretError;
use crate::model::Declined;
use crate::ports::{Clock, Withdrawal};
use crate::sync::locked;

/// How long the person has for each window and each authentication.
const LIMIT: Duration = Duration::from_secs(5 * 60);

/// How many wait while another one has the person.
const MOST_WAITING: usize = 5;

/// How often one that waits looks whether its caller is still there.
const LOOK: Duration = Duration::from_millis(100);

/// The line before the person. Whoever wants something of them takes a turn first. Without that, a
/// person who expects one prompt would confirm another one.
pub(super) struct PersonDesk {
    clock: Arc<dyn Clock>,
    line: Mutex<Line>,
    moved: Condvar,
    /// Raised by each one that has to wait, once it is in the line.
    #[cfg(test)]
    pub(super) lined_up: super::testing::Signal,
}

#[derive(Default)]
struct Line {
    taken: bool,
    /// Those that wait, the first one first, by the numbers they drew.
    waiting: VecDeque<u64>,
    next: u64,
}

impl PersonDesk {
    pub(super) fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            line: Mutex::default(),
            moved: Condvar::new(),
            #[cfg(test)]
            lined_up: super::testing::Signal::default(),
        }
    }

    /// Waits for the person, in the order of arrival.
    ///
    /// # Errors
    /// [`SecretError::Busy`] at once when too many wait already, and [`Declined::Withdrawn`] when the
    /// caller left first.
    pub(super) fn turn<'a>(&'a self, withdrawal: &'a Withdrawal) -> Result<Turn<'a>, SecretError> {
        let mut line = locked(&self.line);
        if usize::from(line.taken) + line.waiting.len() > MOST_WAITING {
            return Err(SecretError::Busy);
        }
        let number = line.next;
        line.next += 1;
        line.waiting.push_back(number);
        #[cfg(test)]
        if line.taken {
            self.lined_up.raise();
        }
        loop {
            if withdrawal.is_withdrawn() {
                line.waiting.retain(|waiting| *waiting != number);
                self.moved.notify_all();
                return Err(Declined::Withdrawn.into());
            }
            if !line.taken && line.waiting.front() == Some(&number) {
                line.waiting.pop_front();
                line.taken = true;
                return Ok(Turn {
                    desk: self,
                    withdrawal,
                });
            }
            (line, _) = self
                .moved
                .wait_timeout(line, LOOK)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// The right to put something to the person, until it is dropped, also by a thread that fails. The only
/// way to ask them anything is through it.
pub(super) struct Turn<'a> {
    desk: &'a PersonDesk,
    withdrawal: &'a Withdrawal,
}

impl Turn<'_> {
    /// The answer to what `call` asks under the limit and the withdrawal it is given.
    ///
    /// # Errors
    /// What `call` says, and [`Declined`] for a yes that came after the limit or after the caller left:
    /// a window or a prompt that should have been closed by then may still have been answered.
    pub(super) fn ask<T>(
        &self,
        call: impl FnOnce(Duration, &Withdrawal) -> Result<T, Declined>,
    ) -> Result<T, Declined> {
        let asked = self.desk.clock.now();
        let answer = call(LIMIT, self.withdrawal)?;
        if self.withdrawal.is_withdrawn() {
            Err(Declined::Withdrawn)
        } else if self.desk.clock.now() - asked > LIMIT {
            Err(Declined::TimedOut)
        } else {
            Ok(answer)
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        locked(&self.desk.line).taken = false;
        self.desk.moved.notify_all();
    }
}

#[cfg(test)]
mod tests;
