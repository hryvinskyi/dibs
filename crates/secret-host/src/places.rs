//! Where the host process keeps its files.

use std::path::{Path, PathBuf};

use yw_secret::wire;

use crate::{Account, HostError, PrivateDirectory};

/// The names of the directories below the one all are in.
const JOURNALS: &str = "journal";
const OUTPUTS: &str = "outputs";
const RUNS: &str = "runs";

/// The places of the host process, all under one directory of the person's home. Made from the account
/// record, they are the same whatever environment the process was started with.
///
/// The paths are for what takes nothing but a path, as a socket does. Files are opened through the
/// directories the `open…` calls give: each call goes there anew from the home, makes the directories
/// that are missing, for the person alone, and refuses what stands in the place of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    home: PathBuf,
}

impl Places {
    /// The name of the file the one host process holds a lock on.
    pub const LOCK_FILE: &str = "host.lock";

    /// The name of the file that says which keychain item is the vault.
    pub const VAULT_POINTER: &str = "vault";

    /// The places of `account`.
    pub fn of(account: &Account) -> Self {
        Self::under(account.home())
    }

    /// The places under `home`.
    pub fn under(home: &Path) -> Self {
        Self {
            home: home.to_owned(),
        }
    }

    /// The directory all others are in.
    pub fn directory(&self) -> PathBuf {
        wire::directory(&self.home)
    }

    /// The socket.
    pub fn socket(&self) -> PathBuf {
        wire::socket(&self.home)
    }

    /// The file the one host process holds a lock on.
    pub fn lock_file(&self) -> PathBuf {
        self.directory().join(Self::LOCK_FILE)
    }

    /// The file that says which keychain item is the vault.
    pub fn vault_pointer(&self) -> PathBuf {
        self.directory().join(Self::VAULT_POINTER)
    }

    /// Opens the directory all others are in.
    ///
    /// The home and the directories on the way are the person's other programs' too. They must belong
    /// to the person, and nobody else may change what is in them. This one and those below it nobody
    /// else may even look into.
    ///
    /// # Errors
    /// [`HostError::Refused`] and [`HostError::Io`], for this directory or one on the way. The home
    /// itself is never made.
    pub fn open_directory(&self) -> Result<PrivateDirectory, HostError> {
        PrivateDirectory::below(&self.home, &wire::directory(Path::new("")))
    }

    /// Opens the directory of the journals.
    ///
    /// # Errors
    /// As [`open_directory`](Self::open_directory).
    pub fn open_journals(&self) -> Result<PrivateDirectory, HostError> {
        self.open_directory()?.subdirectory(JOURNALS)
    }

    /// Opens the directory of the sealed outputs.
    ///
    /// # Errors
    /// As [`open_directory`](Self::open_directory).
    pub fn open_outputs(&self) -> Result<PrivateDirectory, HostError> {
        self.open_directory()?.subdirectory(OUTPUTS)
    }

    /// Opens the directory of what runs are given.
    ///
    /// # Errors
    /// As [`open_directory`](Self::open_directory).
    pub fn open_runs(&self) -> Result<PrivateDirectory, HostError> {
        self.open_directory()?.subdirectory(RUNS)
    }
}
