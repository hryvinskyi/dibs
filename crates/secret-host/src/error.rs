//! What the adapters of this crate fail with.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Why something that stands in a place of this crate is not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum Fault {
    /// A link, a file or something else stands where a directory belongs.
    #[error("is not a directory")]
    NotADirectory,
    /// A link, a directory, a pipe or something else stands where a file belongs.
    #[error("is not a regular file")]
    NotAFile,
    /// It belongs to another user.
    #[error("belongs to another user")]
    OtherOwner,
    /// Its permission bits let other users do what they may not.
    #[error("is open to other users")]
    OpenToOthers,
    /// The file has another name as well, so to write it would change what stands there.
    #[error("has another name as well")]
    OtherName,
    /// The name is none of a thing in the directory itself.
    #[error("is not a name in its directory")]
    NotAName,
    /// The system takes no socket at so long a path.
    #[error("is too long a path for a socket")]
    PathTooLong,
    /// Something else was put in its place since it was made.
    #[error("was exchanged")]
    Exchanged,
    /// It holds more than is ever put there.
    #[error("holds too much")]
    TooMuch,
}

/// Why an adapter of this crate could not do its work. The text can name a path of the person's home:
/// it is for the host process's own log and not for the one who asked.
#[derive(Debug, Error)]
pub enum HostError {
    /// The system knows no account of the user this process runs as.
    #[error("the user of this process has no account record")]
    NoAccount,
    /// The account record names no home to start from.
    #[error("the account record of this user names no home")]
    NoHome,
    /// What stands at `path` is not used.
    #[error("{path} {fault}")]
    Refused {
        /// Where it stands.
        path: PathBuf,
        /// What is wrong with it.
        fault: Fault,
    },
    /// The system did not do what was asked for at `path`.
    #[error("{path} could not be used")]
    Io {
        /// Where.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// Another host process holds the lock on these places.
    #[error("another host process runs already")]
    AnotherRuns,
    /// The system did not give this process what it needs to run.
    #[error("the host process could not be made ready")]
    NotReady(#[source] io::Error),
    /// The account record could not be read.
    #[error("the account record of this user could not be read")]
    Account(#[source] io::Error),
}
