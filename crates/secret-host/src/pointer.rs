//! The file that says which keychain item is the vault.

use std::io;

use crate::directory::read_at_most;
use crate::{HostError, Places};

/// The longest name that is read. Those that are written are far shorter.
const MOST: usize = 1024;

/// The name of the item that is the vault, in a file of its own.
///
/// Any program of the user can write another name there, or delete the file. It can make the vault
/// count as lost with that, and point at an item of its own making; it learns no value either way.
#[derive(Debug, Clone)]
pub struct VaultPointer {
    places: Places,
}

impl VaultPointer {
    /// The file in `places`.
    pub fn new(places: Places) -> Self {
        Self { places }
    }

    /// The name that is kept, or none when there is no file, or one that holds no name.
    ///
    /// # Errors
    /// The failure to read it, also when what stands there is not a file of this user alone.
    pub fn read(&self) -> io::Result<Option<String>> {
        let directory = self.places.open_directory().map_err(failed)?;
        let Some(file) = directory.open(Places::VAULT_POINTER).map_err(failed)? else {
            return Ok(None);
        };
        Ok(read_at_most(&file, MOST)?
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .filter(|name| !name.is_empty()))
    }

    /// Keeps `name` in place of the one there, in one step, and returns once that outlasts a crash.
    ///
    /// # Errors
    /// The failure to write it or to make it last. [`read`](Self::read) says then which of the two is
    /// kept.
    pub fn write(&self, name: &str) -> io::Result<()> {
        let directory = self.places.open_directory().map_err(failed)?;
        directory
            .replace(Places::VAULT_POINTER, name.as_bytes())
            .map_err(failed)
    }
}

#[cfg(target_os = "macos")]
impl yw_secret_macos::PointerStore for VaultPointer {
    fn read(&self) -> io::Result<Option<String>> {
        Self::read(self)
    }

    fn write(&self, name: &str) -> io::Result<()> {
        Self::write(self, name)
    }
}

fn failed(error: HostError) -> io::Error {
    io::Error::other(error)
}
