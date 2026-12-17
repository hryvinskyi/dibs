//! What the host process settles for itself before it starts. All of it is for the whole process, so it
//! is for a program's `main` to call and not for a library.

use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::panic;
use std::thread;

use rustix::process::{Resource, Rlimit, setrlimit};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::low_level::pipe;

use crate::{HostError, Stop};

/// Has the signals that end a process end the serving instead, so that its programs are ended and its
/// windows closed first.
///
/// # Errors
/// [`HostError::NotReady`].
pub fn end_on_signals(stop: &Stop) -> Result<(), HostError> {
    let (mut arrived, arrives) = UnixStream::pair().map_err(HostError::NotReady)?;
    for signal in [SIGTERM, SIGINT, SIGHUP] {
        arrives
            .try_clone()
            .and_then(|to| pipe::register(signal, to))
            .map_err(HostError::NotReady)?;
    }
    let stop = stop.clone();
    thread::Builder::new()
        .name("signals".to_owned())
        .spawn(move || {
            while let Err(error) = arrived.read(&mut [0]) {
                if error.kind() != ErrorKind::Interrupted {
                    break;
                }
            }
            stop.stop();
        })
        .map_err(HostError::NotReady)?;
    Ok(())
}

/// Keeps this process, and every program it starts, from leaving its memory in a core file, where the
/// values in it could be read. None of them can allow it again.
///
/// # Errors
/// [`HostError::NotReady`].
pub fn keep_no_core_files() -> Result<(), HostError> {
    let none = Rlimit {
        current: Some(0),
        maximum: Some(0),
    };
    setrlimit(Resource::Core, none).map_err(|error| HostError::NotReady(error.into()))
}

/// Has a thread that panics say where, and not with what: its message can hold whatever the thread
/// worked on.
pub fn say_only_where_a_thread_failed() {
    panic::set_hook(Box::new(|failure| {
        let place = failure
            .location()
            .map_or_else(|| "a place unknown".to_owned(), ToString::to_string);
        let _ = writeln!(io::stderr(), "a thread failed at {place}");
    }));
}
