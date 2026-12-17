//! The host process as a whole.

use std::fmt;
use std::io::{ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use yw_secret::use_cases::Ports;

use crate::server::Server;
use crate::station::Station;
use crate::{HostError, Log, Places};

/// How long the host process waits for a caller, and how often it looks after its places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// From the connection to the end of the request, the hello and its answer included.
    pub asking: Duration,
    /// For the whole answer to be read.
    pub answering: Duration,
    /// How often it looks whether the lock file and the socket are still its own.
    pub looking: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            asking: Duration::from_secs(5),
            answering: Duration::from_secs(10),
            looking: Duration::from_secs(5),
        }
    }
}

/// Why a host process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// It was told to.
    Told,
    /// Its lock file or its socket was deleted, moved or exchanged, so no caller reaches it any more.
    /// Another one can be started.
    Displaced,
}

/// Ends a host process from any thread. Its clones end the same one.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<Mutex<Told>>);

#[derive(Debug, Default)]
struct Told {
    told: bool,
    /// What the one who listens looks at beside the socket, once there is one who listens.
    wakes: Option<UnixStream>,
}

impl Stop {
    /// Has it take no more requests, withdraw those it works on, and end. One that does not serve yet
    /// ends as soon as it does.
    pub fn stop(&self) {
        let mut told = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        told.told = true;
        told.wake();
    }

    /// Gives what can be read from once it is told to stop.
    fn listener(&self) -> std::io::Result<UnixStream> {
        let (listens, wakes) = UnixStream::pair()?;
        wakes.set_nonblocking(true)?;
        let mut told = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        told.wakes = Some(wakes);
        if told.told {
            told.wake();
        }
        Ok(listens)
    }
}

impl Told {
    fn wake(&mut self) {
        if let Some(wakes) = &mut self.wakes {
            // One byte is enough, and one that was not read yet is one.
            while wakes
                .write(&[0])
                .is_err_and(|error| error.kind() == ErrorKind::Interrupted)
            {}
        }
    }
}

type Step = Box<dyn FnOnce(&Log) + Send>;

/// A host process: the use cases over the adapters it is given, and the socket they are asked through.
///
/// Built from the ports, it is the same with the real adapters and with others. `main` and tests
/// choose those; nothing here does.
///
/// **What it takes of a connection.** A caller sends a hello, waits for the answer, sends one request,
/// reads one answer, and the connection ends. From the request to the answer it keeps its whole end open
/// and sends nothing: to close it, or only its writing half, or to send more, withdraws the request.
/// What is no message, or one of another protocol, is answered with the reason. A connection that only
/// stays open is ended without a word, after [`Limits::asking`] or for a newer one when there are many.
pub struct Host {
    ports: Ports,
    log: Log,
    limits: Limits,
    steps: Vec<Step>,
    stop: Stop,
}

impl Host {
    /// One that works with `ports` and writes what fails inside it to `log`.
    pub fn new(ports: Ports, log: Log) -> Self {
        Self {
            ports,
            log,
            limits: Limits::default(),
            steps: Vec::new(),
            stop: Stop::default(),
        }
    }

    /// The same with other limits.
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// The same with a step more to take at the start: after the places are this process's alone, so
    /// that it clears away nothing another one works with, and before the first request. Steps are taken
    /// in the order they are given here. What fails in one is for the log, and the start goes on.
    #[must_use]
    pub fn at_start(mut self, step: impl FnOnce(&Log) + Send + 'static) -> Self {
        self.steps.push(Box::new(step));
        self
    }

    /// What ends it.
    pub fn stopper(&self) -> Stop {
        self.stop.clone()
    }

    /// Takes `places` and answers on the socket there, in threads of its own.
    ///
    /// # Errors
    /// [`HostError`]: it does not serve then. [`HostError::AnotherRuns`] when another one does, over the
    /// same places; nothing was changed there then.
    pub fn serve(self, places: &Places) -> Result<Serving, HostError> {
        let station = Station::take(places)?;
        for step in self.steps {
            step(&self.log);
        }
        let told = self.stop.listener().map_err(HostError::NotReady)?;
        let server = Arc::new(Server::new(self.ports, self.log, self.limits));
        let socket = station.open_socket()?;
        let thread = thread::Builder::new()
            .name("socket".to_owned())
            .spawn(move || server.run(&station, socket, &told))
            .map_err(HostError::NotReady)?;
        Ok(Serving {
            stop: self.stop,
            thread: Some(thread),
        })
    }
}

impl fmt::Debug for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Host")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

/// A host process that serves. Dropped, it is told to stop and waited for.
#[derive(Debug)]
pub struct Serving {
    stop: Stop,
    thread: Option<JoinHandle<End>>,
}

impl Serving {
    /// Waits until it ended. Its windows are closed then, its programs ended, its socket is gone and
    /// another one can take the places.
    pub fn wait(mut self) -> End {
        self.join()
    }

    fn join(&mut self) -> End {
        let ended = self.thread.take().map(JoinHandle::join);
        // A thread that failed let go of its places as well.
        ended.and_then(Result::ok).unwrap_or(End::Displaced)
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        if self.thread.is_some() {
            self.stop.stop();
            self.join();
        }
    }
}
