//! The system's folder for temporary files.

use std::fs;

use nix::errno::Errno;
use nix::fcntl::{AtFlags, openat};
use nix::sys::stat::{SFlag, fstatat, mkdirat};
use nix::unistd::{Uid, UnlinkatFlags, unlinkat};

use super::{
    AS_DIRECTORY, DEEPEST, DIRECTORY_RIGHTS, File, HostError, Kind, MOST_REMOVED, Metadata,
    MetadataExt, Mode, OFlag, OsStr, PathBuf, PrivateDirectory, Tree, entry, failed, io_error,
    open, refused,
};
use crate::Fault;

/// Where every system has it. It is a constant: whoever starts this process chooses its environment.
const PLACE: &str = "/tmp";

/// The bit that lets only the owner of a thing in a folder delete or rename it, however many may write
/// to the folder.
const ONLY_OWNERS_DELETE: u32 = 0o1000;

/// The folder all users keep temporary files in. Its path is short, which a person's own places are not.
///
/// Anyone can put anything there under any name. So what is made here is refused where something stands
/// already, and nothing of another user is deleted or looked into.
#[derive(Debug)]
pub(crate) struct SharedTemporary {
    opened: File,
    path: PathBuf,
}

impl SharedTemporary {
    /// Opens it by its real path.
    pub(crate) fn open() -> Result<Self, HostError> {
        let path = fs::canonicalize(PLACE).map_err(|source| HostError::Io {
            path: PLACE.into(),
            source,
        })?;
        let opened = open(&path, AS_DIRECTORY | OFlag::O_NOFOLLOW, Mode::empty())
            .map(File::from)
            .map_err(|error| failed(&path, error, Kind::Shared))?;
        let found = opened.metadata().map_err(|source| HostError::Io {
            path: path.clone(),
            source,
        })?;
        match fault(&found) {
            Some(fault) => Err(refused(&path, fault)),
            None => Ok(Self { opened, path }),
        }
    }

    /// Makes the directory `name` in it, for this user alone, and opens it.
    ///
    /// # Errors
    /// [`HostError::Io`], also when anything stands there already, and [`HostError::Refused`] when it was
    /// exchanged since it was made.
    pub(crate) fn make(&self, name: &str) -> Result<PrivateDirectory, HostError> {
        let name = OsStr::new(name);
        let path = entry(&self.path, name)?;
        mkdirat(&self.opened, name, DIRECTORY_RIGHTS)
            .map_err(|error| io_error(path.clone(), error))?;
        let flags = AS_DIRECTORY | OFlag::O_NOFOLLOW;
        let opened = openat(&self.opened, name, flags, Mode::empty())
            .map(File::from)
            .map_err(|error| failed(&path, error, Kind::Private))?;
        Kind::Private.check(&opened, &path)?;
        Ok(PrivateDirectory { opened, path })
    }

    /// Deletes what this user has at `name`, a directory with everything in it. A link is deleted and not
    /// followed. What is gone already is deleted, and what another user has there is none of it.
    pub(crate) fn remove(&self, name: &str) -> Result<(), HostError> {
        let name = OsStr::new(name);
        let path = entry(&self.path, name)?;
        let failed = |error| io_error(path.clone(), error);
        let found = match fstatat(&self.opened, name, AtFlags::AT_SYMLINK_NOFOLLOW) {
            Err(Errno::ENOENT) => return Ok(()),
            found => found.map_err(failed)?,
        };
        if !is_own(found.st_uid) {
            return Ok(());
        }
        let how = if found.st_mode & SFlag::S_IFMT.bits() == SFlag::S_IFDIR.bits() {
            let all = Tree {
                opened: &self.opened,
                path: &self.path,
            };
            let opened = all.open(name, found.st_mode).map_err(failed)?;
            // Asked of the open one: the name can lead to another one since it was looked at.
            let found = opened.metadata().map_err(|source| HostError::Io {
                path: path.clone(),
                source,
            })?;
            if !is_own(found.uid()) {
                return Ok(());
            }
            let inner = Tree {
                opened: &opened,
                path: &path,
            };
            let mut left = MOST_REMOVED;
            inner.empty(DEEPEST, &mut left)?;
            UnlinkatFlags::RemoveDir
        } else {
            UnlinkatFlags::NoRemoveDir
        };
        match unlinkat(&self.opened, name, how) {
            Ok(()) | Err(Errno::ENOENT) => Ok(()),
            Err(error) => Err(failed(error)),
        }
    }
}

/// What is wrong with the folder, when another user could take away what this one has in it.
fn fault(found: &Metadata) -> Option<Fault> {
    let others_may_write = found.mode() & 0o022 != 0;
    if found.uid() != 0 && !is_own(found.uid()) {
        Some(Fault::OtherOwner)
    } else if others_may_write && found.mode() & ONLY_OWNERS_DELETE == 0 {
        Some(Fault::OpenToOthers)
    } else {
        None
    }
}

fn is_own(owner: u32) -> bool {
    owner == Uid::effective().as_raw()
}
