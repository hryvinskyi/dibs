//! The files of a database on the disk: the database itself, the journals SQLite keeps beside it,
//! and the hidden files a database is written under before it has a name.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// What SQLite adds to a database's name for the journals it keeps beside it.
const JOURNALS: [&str; 3] = ["-journal", "-wal", "-shm"];

/// `path` with `suffix` added to its name.
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Flushes the directory entry of `path`, so a rename survives a power loss. Only some systems can
/// open a directory for that; elsewhere the rename is left to the file system.
///
/// # Errors
/// The failure to open or flush the directory.
#[cfg(unix)]
pub fn sync_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => File::open(parent)?.sync_all(),
        _ => Ok(()),
    }
}

/// Flushes the directory entry of `path`, so a rename survives a power loss. Only some systems can
/// open a directory for that; elsewhere the rename is left to the file system.
///
/// # Errors
/// None here.
#[cfg(not(unix))]
pub fn sync_parent(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Removes a database file and its journals, those that exist. The database goes last: while it
/// stands nobody else takes its name, so no journal of it is left for a new database to read. A
/// file that cannot be removed is logged and stays.
pub fn remove_database(path: &Path) {
    let journals = JOURNALS.map(|suffix| with_suffix(path, suffix));
    for file in journals.iter().map(PathBuf::as_path).chain([path]) {
        remove(file);
    }
}

fn remove(file: &Path) {
    match std::fs::remove_file(file) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(file = %file.display(), error = %error, "a file of an unfinished database could not be removed");
        }
    }
}

/// Creates an empty file at `path` that only its owner may read, open for writing.
///
/// # Errors
/// [`io::ErrorKind::AlreadyExists`] when anything stands there, a link that leads nowhere
/// included, or the failure to create it.
fn create_private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Whether anything stands at `path`, a link that leads nowhere included.
pub(crate) fn stands(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// A database under a hidden name that only its owner may read. Dropping it removes it and its
/// journals.
pub(crate) struct Unfinished {
    path: PathBuf,
    named: bool,
}

impl Unfinished {
    /// Creates an empty file beside `neighbour`, under a name with `purpose` in it that nobody
    /// else uses, and answers it open for writing too.
    ///
    /// # Errors
    /// The failure to create it; [`io::ErrorKind::InvalidInput`] when `neighbour` names no file.
    pub(crate) fn beside(neighbour: &Path, purpose: &str) -> io::Result<(Self, File)> {
        let Some(name) = neighbour.file_name() else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let mut count = 0_u32;
        loop {
            let mut hidden = OsString::from(".");
            hidden.push(name);
            hidden.push(format!(".{purpose}-{count}"));
            let path = neighbour.with_file_name(hidden);
            match create_private(&path) {
                Ok(file) => return Ok((Self { path, named: false }, file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => count += 1,
                Err(error) => return Err(error),
            }
        }
    }

    /// Where it is.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Flushes it to the disk, gives it the name `to` and answers its size in bytes. When that
    /// fails at any step, neither of its names stands afterwards.
    ///
    /// A rename replaces what stands at the name, so the name is taken first with an empty file,
    /// which only succeeds where nothing stands. The rename then replaces that file. A hard link
    /// would refuse a taken name by itself, but not every file system has them.
    ///
    /// # Errors
    /// [`io::ErrorKind::AlreadyExists`] when anything stands at `to`, which is left as it is; the
    /// failure to flush it, to take the name, to rename it, or to flush its directory.
    pub(crate) fn name(mut self, to: &Path) -> io::Result<u64> {
        let file = File::open(&self.path)?;
        file.sync_all()?;
        let bytes = file.metadata()?.len();
        drop(file);
        drop(create_private(to)?);
        if let Err(error) = std::fs::rename(&self.path, to) {
            remove(to);
            return Err(error);
        }
        self.named = true;
        if let Err(error) = sync_parent(to) {
            remove(to);
            return Err(error);
        }
        Ok(bytes)
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if !self.named {
            remove_database(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suffix_is_added_to_the_whole_name() {
        assert_eq!(
            with_suffix(Path::new("/data/yw.db"), "-wal"),
            PathBuf::from("/data/yw.db-wal")
        );
    }

    #[test]
    fn a_file_is_not_named_over_one_that_came_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("widgets.yw");
        let (unfinished, _) = Unfinished::beside(&to, "exporting").unwrap();
        let hidden = unfinished.path().to_owned();
        std::fs::write(&to, "came meanwhile").unwrap();

        let refusal = unfinished.name(&to).unwrap_err();

        assert_eq!(refusal.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&to).unwrap(), b"came meanwhile");
        assert!(!hidden.exists(), "the file without a name is removed");
    }
}
