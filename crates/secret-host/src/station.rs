//! The places as one host process holds them: the lock that keeps every other away, and the socket.

use std::ffi::OsStr;
use std::fs::{File, TryLockError};
use std::io;
use std::os::unix::net::{SocketAddr, UnixListener};
use std::path::PathBuf;

use crate::directory::Identity;
use crate::{Fault, HostError, Places, PrivateDirectory};

/// Places that are this process's alone until this is dropped. Nothing of them is touched before: a
/// second host process would clear away what the first one works with.
#[derive(Debug)]
pub(crate) struct Station {
    directory: PrivateDirectory,
    /// The system lets go of its lock however this process ends.
    lock: File,
    socket: PathBuf,
}

/// The socket, at its path as long as this is there.
#[derive(Debug)]
pub(crate) struct Socket {
    pub(crate) listener: UnixListener,
    identity: Identity,
}

impl Station {
    /// Takes `places`, and deletes what stands where the socket belongs.
    ///
    /// # Errors
    /// [`HostError::AnotherRuns`]; [`HostError::Refused`] and [`HostError::Io`].
    pub(crate) fn take(places: &Places) -> Result<Self, HostError> {
        let socket = places.socket();
        // The only thing this refuses is the length.
        SocketAddr::from_pathname(&socket).map_err(|_| HostError::Refused {
            path: socket.clone(),
            fault: Fault::PathTooLong,
        })?;
        let directory = places.open_directory()?;
        let lock = directory.open_or_create(Places::LOCK_FILE)?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => HostError::AnotherRuns,
            TryLockError::Error(source) => HostError::Io {
                path: places.lock_file(),
                source,
            },
        })?;
        let station = Self {
            directory,
            lock,
            socket,
        };
        // A file that was deleted can be locked as well, and the next process would make another one.
        if !station.has_lock() {
            return Err(HostError::Refused {
                path: places.lock_file(),
                fault: Fault::Exchanged,
            });
        }
        station.directory.remove_tree(station.socket_name())?;
        Ok(station)
    }

    /// Makes the socket. From here on callers can connect.
    ///
    /// # Errors
    /// [`HostError::Refused`] when it is not in the directory this process holds, or not there any more;
    /// [`HostError::Io`].
    pub(crate) fn open_socket(&self) -> Result<Socket, HostError> {
        let failed = |source| HostError::Io {
            path: self.socket.clone(),
            source,
        };
        let listener = UnixListener::bind(&self.socket).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        // Until here nobody else could reach it either, since the directory is closed to them.
        self.directory.close_to_others(self.socket_name())?;
        let identity =
            self.directory
                .identity(self.socket_name())
                .ok_or_else(|| HostError::Refused {
                    path: self.socket.clone(),
                    fault: Fault::Exchanged,
                })?;
        Ok(Socket { listener, identity })
    }

    /// Whether the lock and `socket` are still what stands at their paths. Where they are not, callers
    /// reach another process or none, and a second host process can start.
    pub(crate) fn still_holds(&self, socket: &Socket) -> bool {
        self.has_lock() && self.has(socket)
    }

    /// Stops listening, and deletes the socket unless it is another one's.
    pub(crate) fn close_socket(&self, socket: Socket) {
        if self.has(&socket) {
            // It is of no use once nobody listens, and the next process deletes it.
            let _ = self.directory.remove(self.socket_name());
        }
        drop(socket);
    }

    fn has(&self, socket: &Socket) -> bool {
        self.directory.identity(self.socket_name()) == Some(socket.identity)
    }

    fn has_lock(&self) -> bool {
        let held = || -> io::Result<_> { Ok(Identity::of(&self.lock.metadata()?)) };
        held().is_ok_and(|held| self.directory.identity(Places::LOCK_FILE) == Some(held))
    }

    /// The name of the socket in the directory. An empty one, which a path without one would give, is
    /// refused there.
    fn socket_name(&self) -> &str {
        let name = self.socket.file_name().and_then(OsStr::to_str);
        name.unwrap_or_default()
    }
}

impl Drop for Station {
    /// Lets go of the lock at once. A program that is just being started shares what this process has
    /// open until it runs, and to close the file here would leave the lock to it for that moment.
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}
