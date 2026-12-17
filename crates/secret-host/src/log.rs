//! The host process's own log.

use std::error::Error;
use std::io::Write;
use std::iter;
use std::sync::{Arc, Mutex, PoisonError};

use yw_secret::model::shown;
use yw_secret::ports::Clock;

/// Where the host process writes what failed inside it, for the person who looks for the reason. It is
/// one line for each, with the time. Whoever writes one leaves out the arguments, the reason and the
/// output of a run; a value is in no error there is.
#[derive(Clone)]
pub struct Log {
    to: Arc<Mutex<dyn Write + Send>>,
    clock: Arc<dyn Clock>,
}

impl Log {
    /// A log that is written to `to`.
    pub fn new(to: impl Write + Send + 'static, clock: Arc<dyn Clock>) -> Self {
        Self {
            to: Arc::new(Mutex::new(to)),
            clock,
        }
    }

    /// Writes `text` down, on one line whatever is in it. When that fails there is nowhere to say so.
    pub fn note(&self, text: &str) {
        let now = self.clock.now();
        let line = format!("{} {} UTC {}\n", now.date(), now.time(), shown(text));
        let mut to = self.to.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = to.write_all(line.as_bytes()).and_then(|()| to.flush());
    }

    /// Writes down that `what` failed, with `error` and everything that caused it.
    pub fn problem(&self, what: &str, error: &(dyn Error + 'static)) {
        let causes: Vec<_> = iter::successors(Some(error), |&error| error.source())
            .map(ToString::to_string)
            .collect();
        self.note(&format!("{what}: {}", causes.join(": ")));
    }
}
