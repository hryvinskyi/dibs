//! Keeping the descriptors of this process from the programs it starts.

use std::io::{self, PipeReader, PipeWriter};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// macOS makes a connection or a pipe first and keeps it from being inherited only then. A program
/// started in between would hold the connection of somebody else's request, and could answer it, or the
/// pipe with the values of another run. The lock is for the whole process, as its descriptors are, and
/// guards no data.
static TURN: Mutex<()> = Mutex::new(());

/// Waits until no connection is being taken, no pipe made and no program started. It is held for these,
/// and for nothing that waits.
pub(crate) fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes the next connection of `listener`, which must not wait for one.
pub(crate) fn accept(listener: &UnixListener) -> io::Result<UnixStream> {
    let _turn = turn();
    listener.accept().map(|(stream, _)| stream)
}

/// Makes a pipe.
pub(crate) fn pipe() -> io::Result<(PipeReader, PipeWriter)> {
    let _turn = turn();
    io::pipe()
}
