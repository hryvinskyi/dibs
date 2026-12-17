//! Whether an answer of the system counts, apart from the library that gives it.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use yw_secret::model::Declined;
use yw_secret::ports::Withdrawal;

/// How often a withdrawal is looked for. An answer wakes the waiting thread by itself.
const STEP: Duration = Duration::from_millis(50);

/// Wakes a thread that waits for an answer.
struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Waits in this thread for `answer`, and says whether the person is confirmed: only by a success that
/// comes before `limit` is over and before the one who asked withdrew.
///
/// When either comes first, `close` is called once, to take the prompt away, and the answer that this
/// brings is waited for, at most for `patience`.
pub(super) fn settle<E>(
    answer: impl Future<Output = Result<bool, E>>,
    close: impl FnOnce(),
    limit: Duration,
    patience: Duration,
    withdrawal: &Withdrawal,
) -> Result<(), Declined> {
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut answer = pin!(answer);
    let asked = Instant::now();
    let declined = loop {
        let polled = answer.as_mut().poll(&mut context);
        // Looked at after the answer, so that one that came in the same moment does not count.
        let over = if withdrawal.is_withdrawn() {
            Some(Declined::Withdrawn)
        } else if asked.elapsed() >= limit {
            Some(Declined::TimedOut)
        } else {
            None
        };
        match (polled, over) {
            (Poll::Ready(Ok(true)), None) => return Ok(()),
            (Poll::Ready(_), None) => return Err(Declined::Refused),
            (Poll::Ready(_), Some(declined)) => return Err(declined),
            (Poll::Pending, Some(declined)) => break declined,
            (Poll::Pending, None) => {
                thread::park_timeout(STEP.min(limit.saturating_sub(asked.elapsed())));
            }
        }
    };
    close();
    let closed = Instant::now();
    while answer.as_mut().poll(&mut context).is_pending() && closed.elapsed() < patience {
        thread::park_timeout(STEP);
    }
    Err(declined)
}

#[cfg(test)]
mod tests;
