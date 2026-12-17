//! Directories and files for one user alone, in a place where that user's other programs write too.

mod shared;

pub(crate) use shared::SharedTemporary;

use std::ffi::{CString, OsStr};
use std::fs::{File, Metadata};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use nix::dir::Dir;
use nix::errno::Errno;
use nix::fcntl::{AtFlags, OFlag, open, openat, renameat};
use nix::sys::stat::{FchmodatFlags, Mode, SFlag, fchmodat, fstatat, mkdirat, mode_t as ModeBits};
use nix::unistd::{Uid, UnlinkatFlags, unlinkat};

use crate::{Fault, HostError};

/// The rights a directory is made with.
const DIRECTORY_RIGHTS: Mode = Mode::S_IRWXU;

/// The rights a file is made with.
const FILE_RIGHTS: Mode = Mode::S_IRUSR.union(Mode::S_IWUSR);

/// How everything is opened. A pipe nobody writes to does not hold the open call up, and no program
/// started later gets the descriptor.
const ALWAYS: OFlag = OFlag::O_CLOEXEC.union(OFlag::O_NONBLOCK);

/// How a directory is opened.
const AS_DIRECTORY: OFlag = ALWAYS.union(OFlag::O_DIRECTORY);

/// The most names that are read of a directory. Another program can add names without end.
const MOST_NAMES: usize = 10_000;

/// The most things that are deleted at once, and how deep they may nest. Another program can add to
/// them without end.
const MOST_REMOVED: usize = 1_000_000;
const DEEPEST: usize = 100;

/// An open directory that belongs to this user and that nobody else may look into.
///
/// It stays the directory that was checked: when another program moves it and puts something in its
/// place, what is done here is done to the moved one. What is opened in it is never reached through a
/// link, and what is made in it is for this user alone from the first moment.
///
/// Access lists, which some systems have beside the permission bits, are not looked at.
#[derive(Debug)]
pub struct PrivateDirectory {
    opened: File,
    path: PathBuf,
}

/// Which thing of a file system something is, whatever name it stands under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Identity {
    device: u64,
    number: u64,
}

impl Identity {
    /// Of what `found` was asked about.
    pub(crate) fn of(found: &Metadata) -> Self {
        Self {
            device: found.dev(),
            number: found.ino(),
        }
    }
}

/// A file in a directory, as it is listed.
pub(crate) struct Listed {
    pub(crate) name: String,
    /// When its content last changed: the seconds since 1970 and the nanoseconds after.
    pub(crate) changed: (i64, i64),
}

impl PrivateDirectory {
    /// Opens the directory at `way` from `home`. Those on the way, `home` among them, are shared with
    /// other programs; the last one is private. The missing ones are made, all but `home`, which may be
    /// reached through links: it is not the person's programs that choose it.
    pub(crate) fn below(home: &Path, way: &Path) -> Result<Self, HostError> {
        let opened = open(home, AS_DIRECTORY, Mode::empty())
            .map(File::from)
            .map_err(|error| failed(home, error, Kind::Shared))?;
        Kind::Shared.check(&opened, home)?;
        let mut directory = Self {
            opened,
            path: home.to_owned(),
        };
        let mut steps = way.iter().peekable();
        while let Some(step) = steps.next() {
            let kind = if steps.peek().is_some() {
                Kind::Shared
            } else {
                Kind::Private
            };
            directory = directory.step(step, kind)?;
        }
        Ok(directory)
    }

    /// Where it stood when it was opened.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Opens the directory `name` in this one, made first when there is none.
    ///
    /// # Errors
    /// [`HostError::Refused`] when something else stands there, or a directory of another user or open
    /// to one; [`HostError::Io`].
    pub fn subdirectory(&self, name: &str) -> Result<Self, HostError> {
        self.step(OsStr::new(name), Kind::Private)
    }

    /// Makes the directory `name` in this one and opens it.
    ///
    /// # Errors
    /// [`HostError::Io`], also when anything stands there already; otherwise as
    /// [`subdirectory`](Self::subdirectory).
    pub(crate) fn make_subdirectory(&self, name: &str) -> Result<Self, HostError> {
        let path = entry(&self.path, OsStr::new(name))?;
        mkdirat(&self.opened, name, DIRECTORY_RIGHTS).map_err(|error| io_error(path, error))?;
        self.subdirectory(name)
    }

    /// Opens the file `name` for reading, or gives none when there is none.
    ///
    /// # Errors
    /// [`HostError::Refused`] when something else stands there, or a file of another user, open to one
    /// or with a second name; [`HostError::Io`].
    pub fn open(&self, name: &str) -> Result<Option<File>, HostError> {
        match self.file(name, OFlag::O_RDONLY) {
            Err(HostError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                Ok(None)
            }
            opened => opened.map(Some),
        }
    }

    /// Opens the file `name` for reading and for writing at its end, made first when there is none.
    ///
    /// # Errors
    /// As [`open`](Self::open).
    pub fn open_or_create(&self, name: &str) -> Result<File, HostError> {
        self.file(name, OFlag::O_RDWR | OFlag::O_APPEND | OFlag::O_CREAT)
    }

    /// Makes the file `name` and opens it for reading and writing.
    ///
    /// # Errors
    /// [`HostError::Io`], also when anything stands there already.
    pub fn create(&self, name: &str) -> Result<File, HostError> {
        self.file(name, OFlag::O_RDWR | OFlag::O_CREAT | OFlag::O_EXCL)
    }

    /// Puts a file with `content` in the place of the file `name`, or where there is none. Whoever opens
    /// it gets the one or the other as a whole, also after a crash. Returns once the new one would
    /// outlast that.
    pub(crate) fn replace(&self, name: &str, content: &[u8]) -> Result<(), HostError> {
        let path = entry(&self.path, OsStr::new(name))?;
        let fresh = format!("{name}.new");
        self.remove_tree(&fresh)?;
        let mut file = self.create(&fresh)?;
        file.write_all(content)
            .and_then(|()| file.sync_all())
            .map_err(|source| HostError::Io {
                path: self.path.join(&fresh),
                source,
            })?;
        renameat(&self.opened, fresh.as_str(), &self.opened, name)
            .map_err(|error| io_error(path, error))?;
        self.sync()
    }

    /// Closes what stands at `name` to everyone but this user. A link is not followed.
    pub(crate) fn close_to_others(&self, name: &str) -> Result<(), HostError> {
        let path = entry(&self.path, OsStr::new(name))?;
        let no_link = FchmodatFlags::NoFollowSymlink;
        fchmodat(&self.opened, name, FILE_RIGHTS, no_link).map_err(|error| io_error(path, error))
    }

    /// What stands at the path of `name` now, or none when nothing does, or when another directory has
    /// taken the place of this one, which stays open wherever it is moved to.
    pub(crate) fn identity(&self, name: &str) -> Option<Identity> {
        let here = self.opened.metadata().ok()?;
        let there = std::fs::symlink_metadata(&self.path).ok()?;
        if Identity::of(&here) != Identity::of(&there) {
            return None;
        }
        let found = std::fs::symlink_metadata(entry(&self.path, OsStr::new(name)).ok()?).ok()?;
        Some(Identity::of(&found))
    }

    /// Deletes the file `name`, or the link, and not what it leads to. One that is gone already is
    /// deleted.
    pub(crate) fn remove(&self, name: &str) -> Result<(), HostError> {
        let path = entry(&self.path, OsStr::new(name))?;
        match unlinkat(&self.opened, name, UnlinkatFlags::NoRemoveDir) {
            Ok(()) | Err(Errno::ENOENT) => Ok(()),
            Err(error) => Err(io_error(path, error)),
        }
    }

    /// Deletes what stands at `name`, a directory with everything in it. No link is followed: one is
    /// deleted as it is. What is gone already is deleted.
    pub(crate) fn remove_tree(&self, name: &str) -> Result<(), HostError> {
        entry(&self.path, OsStr::new(name))?;
        let mut left = MOST_REMOVED;
        self.tree().remove(OsStr::new(name), DEEPEST, &mut left)
    }

    /// Deletes everything in this directory, each thing after `before` was done for its name. One where
    /// that failed stays. What cannot be deleted does not keep the rest.
    pub(crate) fn clear(
        &self,
        before: impl Fn(&OsStr) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        let mut left = MOST_REMOVED;
        let tree = self.tree();
        let names = tree.names()?;
        names
            .iter()
            .map(|name| OsStr::from_bytes(name.to_bytes()))
            .map(|name| before(name).and_then(|()| tree.remove(name, DEEPEST, &mut left)))
            .fold(Ok(()), Result::and)
    }

    fn tree(&self) -> Tree<'_> {
        Tree {
            opened: &self.opened,
            path: &self.path,
        }
    }

    /// The files in this directory, whatever their rights. Links, directories and the like are left
    /// out, and so are names that are no text.
    pub(crate) fn files(&self) -> Result<Vec<Listed>, HostError> {
        let failed = |error: Errno| io_error(self.path.clone(), error);
        let mut directory = openat(&self.opened, ".", AS_DIRECTORY, Mode::empty())
            .and_then(Dir::from_fd)
            .map_err(failed)?;
        let mut files = Vec::new();
        for (index, entry) in directory.iter().enumerate() {
            if index >= MOST_NAMES {
                return Err(refused(&self.path, Fault::TooMuch));
            }
            let entry = entry.map_err(failed)?;
            let Ok(name) = entry.file_name().to_str() else {
                continue;
            };
            let found = match fstatat(&self.opened, name, AtFlags::AT_SYMLINK_NOFOLLOW) {
                // Deleted since it was listed.
                Err(Errno::ENOENT) => continue,
                found => found.map_err(failed)?,
            };
            if found.st_mode & SFlag::S_IFMT.bits() == SFlag::S_IFREG.bits() {
                files.push(Listed {
                    name: name.to_owned(),
                    changed: (found.st_mtime, found.st_mtime_nsec),
                });
            }
        }
        Ok(files)
    }

    /// Returns once the names in this directory would outlast a crash of the machine.
    pub(crate) fn sync(&self) -> Result<(), HostError> {
        self.opened.sync_all().map_err(|source| HostError::Io {
            path: self.path.clone(),
            source,
        })
    }

    /// Opens the directory `name` in this one, made first when there is none.
    fn step(&self, name: &OsStr, kind: Kind) -> Result<Self, HostError> {
        let path = entry(&self.path, name)?;
        let flags = AS_DIRECTORY | OFlag::O_NOFOLLOW;
        let mut opened = openat(&self.opened, name, flags, Mode::empty());
        if matches!(opened, Err(Errno::ENOENT)) {
            match mkdirat(&self.opened, name, DIRECTORY_RIGHTS) {
                Ok(()) => self.sync()?,
                // Another one made it first. It is checked like any other.
                Err(Errno::EEXIST) => {}
                Err(error) => return Err(io_error(path, error)),
            }
            opened = openat(&self.opened, name, flags, Mode::empty());
        }
        let opened = opened
            .map(File::from)
            .map_err(|error| failed(&path, error, kind))?;
        kind.check(&opened, &path)?;
        Ok(Self { opened, path })
    }

    fn file(&self, name: &str, flags: OFlag) -> Result<File, HostError> {
        let path = entry(&self.path, OsStr::new(name))?;
        let flags = ALWAYS | OFlag::O_NOFOLLOW | flags;
        let opened = openat(&self.opened, name, flags, FILE_RIGHTS)
            .map(File::from)
            .map_err(|error| failed(&path, error, Kind::File))?;
        Kind::File.check(&opened, &path)?;
        Ok(opened)
    }
}

/// Where `name` stands, when it is the name of something in the very directory at `above`.
fn entry(above: &Path, name: &OsStr) -> Result<PathBuf, HostError> {
    let path = above.join(name);
    let bytes = name.as_encoded_bytes();
    if matches!(bytes, b"" | b"." | b"..") || bytes.contains(&b'/') {
        return Err(refused(&path, Fault::NotAName));
    }
    Ok(path)
}

/// A directory whose content is deleted, whoever made it and whatever its rights.
struct Tree<'a> {
    opened: &'a File,
    path: &'a Path,
}

impl Tree<'_> {
    fn remove(&self, name: &OsStr, depth: usize, left: &mut usize) -> Result<(), HostError> {
        let path = self.path.join(name);
        let failed = |error| io_error(path.clone(), error);
        *left = left
            .checked_sub(1)
            .ok_or_else(|| refused(&path, Fault::TooMuch))?;
        let found = match fstatat(self.opened, name, AtFlags::AT_SYMLINK_NOFOLLOW) {
            Err(Errno::ENOENT) => return Ok(()),
            found => found.map_err(failed)?,
        };
        let how = if found.st_mode & SFlag::S_IFMT.bits() == SFlag::S_IFDIR.bits() {
            let depth = depth
                .checked_sub(1)
                .ok_or_else(|| refused(&path, Fault::TooMuch))?;
            let opened = self.open(name, found.st_mode).map_err(failed)?;
            let inner = Tree {
                opened: &opened,
                path: &path,
            };
            inner.empty(depth, left)?;
            UnlinkatFlags::RemoveDir
        } else {
            UnlinkatFlags::NoRemoveDir
        };
        match unlinkat(self.opened, name, how) {
            Ok(()) | Err(Errno::ENOENT) => Ok(()),
            Err(error) => Err(failed(error)),
        }
    }

    /// Opens the directory `name` in this one, with the right to delete in it.
    fn open(&self, name: &OsStr, mode: ModeBits) -> nix::Result<File> {
        if Mode::from_bits_truncate(mode) & Mode::S_IRWXU != Mode::S_IRWXU {
            let no_link = FchmodatFlags::NoFollowSymlink;
            fchmodat(self.opened, name, DIRECTORY_RIGHTS, no_link)?;
        }
        let flags = AS_DIRECTORY | OFlag::O_NOFOLLOW;
        openat(self.opened, name, flags, Mode::empty()).map(File::from)
    }

    /// Deletes what is in it, and gives the first problem after it tried all.
    fn empty(&self, depth: usize, left: &mut usize) -> Result<(), HostError> {
        self.names()?
            .iter()
            .map(|name| self.remove(OsStr::from_bytes(name.to_bytes()), depth, left))
            .fold(Ok(()), Result::and)
    }

    /// The names of what is in it, all of them before any is deleted: to delete while they are listed can
    /// hide some.
    fn names(&self) -> Result<Vec<CString>, HostError> {
        let failed = |error| io_error(self.path.to_owned(), error);
        let mut directory = openat(self.opened, ".", AS_DIRECTORY, Mode::empty())
            .and_then(Dir::from_fd)
            .map_err(failed)?;
        let mut names = directory
            .iter()
            .take(MOST_REMOVED)
            .map(|entry| entry.map(|entry| entry.file_name().to_owned()))
            .collect::<nix::Result<Vec<_>>>()
            .map_err(failed)?;
        names.retain(|name| !matches!(name.to_bytes(), b"." | b".."));
        Ok(names)
    }
}

/// What something that was opened has to be.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// A directory of this user that nobody else changes.
    Shared,
    /// A directory of this user that is closed to everyone else.
    Private,
    /// A file of this user that is closed to everyone else and stands nowhere else too.
    File,
}

impl Kind {
    /// Checks what was opened, which no program can exchange any more.
    fn check(self, opened: &File, path: &Path) -> Result<(), HostError> {
        let found = opened.metadata().map_err(|source| HostError::Io {
            path: path.to_owned(),
            source,
        })?;
        self.fault(&found)
            .map_or(Ok(()), |fault| Err(refused(path, fault)))
    }

    fn fault(self, found: &Metadata) -> Option<Fault> {
        let (fits, others_may_not) = match self {
            Self::Shared => (found.is_dir(), 0o022),
            Self::Private => (found.is_dir(), 0o077),
            Self::File => (found.is_file(), 0o077),
        };
        if !fits {
            Some(self.other_kind())
        } else if found.uid() != Uid::effective().as_raw() {
            Some(Fault::OtherOwner)
        } else if found.mode() & others_may_not != 0 {
            Some(Fault::OpenToOthers)
        } else if matches!(self, Self::File) && found.nlink() != 1 {
            Some(Fault::OtherName)
        } else {
            None
        }
    }

    const fn other_kind(self) -> Fault {
        match self {
            Self::Shared | Self::Private => Fault::NotADirectory,
            Self::File => Fault::NotAFile,
        }
    }
}

/// Why something was not opened: the system says with these that a link or another kind of thing
/// stands there.
fn failed(path: &Path, error: Errno, kind: Kind) -> HostError {
    match (error, kind) {
        (Errno::ELOOP, _)
        | (Errno::ENOTDIR, Kind::Shared | Kind::Private)
        | (Errno::EISDIR | Errno::ENXIO | Errno::EOPNOTSUPP, Kind::File) => {
            refused(path, kind.other_kind())
        }
        _ => io_error(path.to_owned(), error),
    }
}

fn refused(path: &Path, fault: Fault) -> HostError {
    HostError::Refused {
        path: path.to_owned(),
        fault,
    }
}

fn io_error(path: PathBuf, error: Errno) -> HostError {
    HostError::Io {
        path,
        source: error.into(),
    }
}

/// All of `file`, or none when it holds more than `most` bytes. Another program can make it any size,
/// and can go on writing to it.
pub(crate) fn read_at_most(file: &File, most: usize) -> io::Result<Option<Vec<u8>>> {
    let limit = u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    Ok((bytes.len() <= most).then_some(bytes))
}
