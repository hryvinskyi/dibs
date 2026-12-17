//! Who the host process runs as.

use std::path::{Path, PathBuf};

use nix::unistd::{Uid, User};

use crate::HostError;

/// The user this process runs as, as the system's account record has them. An environment variable such
/// as `HOME` is never asked: whoever starts the process sets those, and would choose its directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    name: String,
    home: PathBuf,
    shell: PathBuf,
}

impl Account {
    /// Reads the record of the user this process acts as.
    ///
    /// # Errors
    /// [`HostError::NoAccount`], [`HostError::NoHome`] and [`HostError::Account`].
    pub fn current() -> Result<Self, HostError> {
        let user = User::from_uid(Uid::effective())
            .map_err(|error| HostError::Account(error.into()))?
            .ok_or(HostError::NoAccount)?;
        if !user.dir.is_absolute() {
            return Err(HostError::NoHome);
        }
        Ok(Self {
            name: user.name,
            home: user.dir,
            shell: user.shell,
        })
    }

    /// The same user with another home, for a host process that keeps its files and runs its programs
    /// somewhere else.
    #[must_use]
    pub fn with_home(mut self, home: &Path) -> Self {
        home.clone_into(&mut self.home);
        self
    }

    /// The name they sign in with.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Their home, an absolute path.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Their login shell.
    pub fn shell(&self) -> &Path {
        &self.shell
    }
}
