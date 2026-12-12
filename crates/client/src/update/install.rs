//! Putting a new binary in place of the installed one, in the installed one's directory.
//!
//! The new binary is written beside the installed one under a temporary name, made executable, and
//! then put in place in one step, so the name never points at half a binary. On macOS and Linux
//! that step is a rename over the installed file, which a running process survives. Windows does
//! not let a running executable be replaced, but lets it be renamed: there the installed one is
//! renamed aside to `<name>.old.exe`, the new one renamed into its place, and the old one deleted
//! by the next start ([`remove_previous`]). When the second rename fails, the first is undone.
//!
//! The program goes by two names, its own and an older one, and a directory may hold it under
//! both. An update replaces the file under the other name too when it is a file of its own, and a
//! program started from a file under the older name alone adds itself under its own name beside
//! it. Neither ever deletes a file to make room: a new file only ever takes a name by a rename.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use yw_domain::program;

use crate::update::UpdateError;

/// The prefix of the temporary file the new binary is written to.
const TEMP_PREFIX: &str = ".yw-update-";

/// The directory `binary` lies in.
///
/// # Errors
/// [`UpdateError::Replace`] when it has none.
pub fn directory_of(binary: &Path) -> Result<PathBuf, UpdateError> {
    binary
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .ok_or_else(|| UpdateError::Replace {
            dir: binary.to_path_buf(),
        })
}

/// Whether this user can create a file in `dir`.
///
/// # Errors
/// [`UpdateError::Unwritable`] when it cannot.
pub fn check_writable(dir: &Path) -> Result<(), UpdateError> {
    tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .tempfile_in(dir)
        .map(drop)
        .map_err(|error| refused(dir, &error))
}

/// Replaces `binary` with `bytes`, made executable.
///
/// # Errors
/// [`UpdateError::Unwritable`] when its directory cannot be written; [`UpdateError::Replace`] when
/// the new binary cannot be put in place, in which case the installed one is kept.
pub fn replace(binary: &Path, bytes: &[u8]) -> Result<(), UpdateError> {
    let dir = directory_of(binary)?;
    let mut temp = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .tempfile_in(&dir)
        .map_err(|error| refused(&dir, &error))?;
    let failed = |error: io::Error| {
        tracing::debug!(error = %error, "the new binary could not be put in place");
        UpdateError::Replace { dir: dir.clone() }
    };
    temp.write_all(bytes).map_err(failed)?;
    temp.as_file().sync_all().map_err(failed)?;
    make_executable(temp.path()).map_err(failed)?;
    put_in_place(temp, binary).map_err(failed)
}

/// Replaces `binary` with `bytes`, then the program's file under its other name in the same
/// directory, when that is a file of its own and not `binary` itself under another path.
///
/// # Errors
/// As [`replace`] for `binary`, which is then kept. A failure on the other file fails nothing: it
/// is answered as `Ok(Some(`[`UpdateError::OtherName`]`))`, with `binary` already replaced.
pub fn replace_under_both_names(
    binary: &Path,
    bytes: &[u8],
) -> Result<Option<UpdateError>, UpdateError> {
    replace_both_with(binary, bytes, &replace)
}

/// What puts `bytes` in place of the file at a path, as [`replace`] does.
type Put<'a> = dyn Fn(&Path, &[u8]) -> Result<(), UpdateError> + 'a;

/// [`replace_under_both_names`], with each file put in place by `put`.
fn replace_both_with(
    binary: &Path,
    bytes: &[u8],
    put: &Put<'_>,
) -> Result<Option<UpdateError>, UpdateError> {
    put(binary, bytes)?;
    let Some(other) = separate_file_under_other_name(binary) else {
        return Ok(None);
    };
    Ok(put(&other, bytes).err().map(|error| {
        tracing::debug!(error = %error, "the program under its other name kept its version");
        UpdateError::OtherName { path: other }
    }))
}

/// The program's file under its other name beside `binary`, with the same extension; none when
/// `binary` carries neither of the program's names.
pub fn other_name_of(binary: &Path) -> Option<PathBuf> {
    let stem = binary.file_stem()?.to_str()?;
    let mut name = OsString::from(program::other_name(stem)?);
    if let Some(extension) = binary.extension() {
        name.push(".");
        name.push(extension);
    }
    Some(binary.with_file_name(name))
}

/// The file under the other name beside `binary`, when it is a regular file that is not `binary`
/// itself: a link, to `binary` or elsewhere, is not one.
fn separate_file_under_other_name(binary: &Path) -> Option<PathBuf> {
    let other = other_name_of(binary)?;
    if !fs::symlink_metadata(&other).ok()?.file_type().is_file() {
        return None;
    }
    let same = match (fs::canonicalize(&other), fs::canonicalize(binary)) {
        (Ok(other), Ok(binary)) => other == binary,
        _ => true,
    };
    (!same).then_some(other)
}

/// The program added under its own name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    /// The program's file under its own name, which the running program is from then on.
    pub path: PathBuf,
    /// Why the older name stays a separate copy beside it, when it could not be made a link.
    pub older_kept: Option<UpdateError>,
}

/// The `dibs` the person started: `first`, the program's first argument, when it is a path (made
/// absolute from the current directory); otherwise the first file of that name, or of that name
/// with the platform's program extension, in a directory of `search_path` (made absolute the same
/// way, since a directory of the search path may be relative); otherwise `running`,
/// the file the program runs from.
pub fn started_file(first: Option<&OsStr>, search_path: Option<&str>, running: &Path) -> PathBuf {
    let Some(first) = first.filter(|first| !first.is_empty()) else {
        return running.to_path_buf();
    };
    let given = Path::new(first);
    if given.components().count() > 1 {
        return std::path::absolute(given).unwrap_or_else(|_| given.to_path_buf());
    }
    let mut with_extension = first.to_os_string();
    with_extension.push(std::env::consts::EXE_SUFFIX);
    let names: &[&OsStr] = if std::env::consts::EXE_SUFFIX.is_empty() {
        &[first]
    } else {
        &[first, &with_extension]
    };
    std::env::split_paths(search_path.unwrap_or_default())
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|candidate| candidate.is_file())
        .map_or_else(
            || running.to_path_buf(),
            |found| std::path::absolute(&found).unwrap_or(found),
        )
}

/// What opens the program's file to be copied.
type Open<'a> = dyn Fn(&Path) -> io::Result<fs::File> + 'a;

/// What puts a link to `target`, a name in `dir`, in place of `path` in one step.
type LinkOver<'a> = dyn Fn(&Path, &OsStr, &Path) -> io::Result<()> + 'a;

/// The steps of adding the own name that touch the platform.
struct Steps<'a> {
    open: &'a Open<'a>,
    /// What makes the older name a link to the own name; `None` where the platform starts no
    /// program through a link, so there the two names stay files of their own, which an update
    /// replaces together.
    link_over: Option<&'a LinkOver<'a>>,
}

/// Links are made on macOS and Linux; Windows starts no program through one.
#[cfg(unix)]
const PLATFORM: Steps<'static> = Steps {
    open: &open_file,
    link_over: Some(&link_over),
};

/// Links are made on macOS and Linux; Windows starts no program through one.
#[cfg(not(unix))]
const PLATFORM: Steps<'static> = Steps {
    open: &open_file,
    link_over: None,
};

fn open_file(path: &Path) -> io::Result<fs::File> {
    fs::File::open(path)
}

/// Adds the program under its own name beside `started`, the `dibs` the person started (see
/// [`started_file`]), when that carries the older name and nothing carries the own name beside it.
/// When `started` is not the program that runs from `running`, it is left alone and the own name
/// goes beside `running` instead.
///
/// A `started` that is a link, where links are made, gets the own name beside it as a link to the
/// same file, and the link and its target are left as they are. Otherwise a copy is streamed into a
/// temporary file made in the directory first, renamed to the own name, and then, where links are
/// made, a link to it is renamed over the older name. Anything else is left as it is, at the cost of
/// one look at the own name when it is already there.
///
/// # Errors
/// [`UpdateError::OwnName`] when the directory cannot be written or a step before the own name
/// exists fails; no temporary file is left, and each name holds a whole program or nothing new. A
/// failure after the own name exists fails nothing: it is answered as [`Added::older_kept`].
pub fn add_own_name(started: &Path, running: &Path) -> Result<Option<Added>, UpdateError> {
    add_own_name_with(started, running, &PLATFORM)
}

/// [`add_own_name`], with the platform's steps given.
fn add_own_name_with(
    started: &Path,
    running: &Path,
    steps: &Steps<'_>,
) -> Result<Option<Added>, UpdateError> {
    let older = started
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| program::started_as(stem) == program::OLDER_NAME);
    let Some(own) = other_name_of(started).filter(|_| older) else {
        return Ok(None);
    };
    if fs::symlink_metadata(&own).is_ok() {
        return Ok(None);
    }
    if started != running && !same_file(started, running) {
        return add_own_name_with(running, running, steps);
    }
    let dir = directory_of(started)?;
    let failed = |error: io::Error| {
        tracing::debug!(error = %error, "the program could not be added under its own name");
        UpdateError::OwnName { dir: dir.clone() }
    };
    let is_link = fs::symlink_metadata(started)
        .map_err(failed)?
        .file_type()
        .is_symlink();
    if is_link && steps.link_over.is_some() {
        return match link_beside(started, &own) {
            Ok(()) => Ok(Some(Added {
                path: own,
                older_kept: None,
            })),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(None),
            Err(error) => Err(failed(error)),
        };
    }
    let mut temp = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .tempfile_in(&dir)
        .map_err(failed)?;
    let mut source = (steps.open)(started).map_err(failed)?;
    io::copy(&mut source, temp.as_file_mut()).map_err(failed)?;
    temp.as_file().sync_all().map_err(failed)?;
    make_executable(temp.path()).map_err(failed)?;
    match temp.persist_noclobber(&own) {
        Ok(_) => {}
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => return Ok(None),
        Err(error) => return Err(failed(error.error)),
    }
    let older_kept = steps.link_over.and_then(|link_over| {
        let own_name = own.file_name().unwrap_or_default();
        link_over(&dir, own_name, started).err().map(|error| {
            tracing::debug!(error = %error, "the older name stays a copy beside the own name");
            UpdateError::OlderNameKept {
                path: started.to_path_buf(),
            }
        })
    });
    Ok(Some(Added {
        path: own,
        older_kept,
    }))
}

/// Whether `one` and `other` are the same file once their links are resolved; not when either
/// cannot be resolved.
fn same_file(one: &Path, other: &Path) -> bool {
    match (fs::canonicalize(one), fs::canonicalize(other)) {
        (Ok(one), Ok(other)) => one == other,
        _ => false,
    }
}

/// Makes `path` a link to what the link `link` points to, written as `link` writes it; both lie
/// in one directory, so a relative target names the same file from either.
#[cfg(unix)]
fn link_beside(link: &Path, path: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(link)?, path)
}

/// No link is made where the platform starts no program through one.
#[cfg(not(unix))]
fn link_beside(_link: &Path, _path: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Puts a link to `target`, a name in `dir`, in place of `path` in one step: the link is made under
/// a temporary name and renamed over `path`.
#[cfg(unix)]
fn link_over(dir: &Path, target: &OsStr, path: &Path) -> io::Result<()> {
    let link = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .make_in(dir, |temp| std::os::unix::fs::symlink(target, temp))?;
    link.persist(path).map(drop).map_err(|error| error.error)
}

/// The name the installed binary is renamed to while the new one takes its place:
/// `yw.exe` → `yw.old.exe`, `yw` → `yw.old`.
pub fn aside_path(binary: &Path) -> PathBuf {
    let stem = binary
        .file_stem()
        .map_or_else(|| "yw".into(), |stem| stem.to_os_string());
    let mut name = stem;
    name.push(".old");
    if let Some(extension) = binary.extension() {
        name.push(".");
        name.push(extension);
    }
    binary.with_file_name(name)
}

/// Deletes the binaries an update renamed aside, under `binary`'s name and under the program's
/// other name beside it, when any is left; anything that keeps one from being deleted (it still
/// runs, it is gone) is left for a later start.
pub fn remove_previous(binary: &Path) {
    for named in std::iter::once(binary.to_path_buf()).chain(other_name_of(binary)) {
        let aside = aside_path(&named);
        if let Err(error) = fs::remove_file(&aside)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::debug!(error = %error, "the binary an update replaced could not be deleted yet");
        }
    }
}

/// Renames `binary` to `aside`, then `new` to `binary`; when the second step fails, `aside` is
/// renamed back. A file already at `aside` is deleted first.
///
/// # Errors
/// The file system's failure; `binary` is then where it was.
pub fn swap_by_rename(binary: &Path, new: &Path, aside: &Path) -> io::Result<()> {
    match fs::remove_file(aside) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    fs::rename(binary, aside)?;
    if let Err(error) = fs::rename(new, binary) {
        if let Err(undo) = fs::rename(aside, binary) {
            tracing::warn!(error = %undo, "the installed binary could not be renamed back");
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(not(windows))]
fn put_in_place(temp: tempfile::NamedTempFile, binary: &Path) -> io::Result<()> {
    temp.persist(binary).map(drop).map_err(|error| error.error)
}

#[cfg(windows)]
fn put_in_place(temp: tempfile::NamedTempFile, binary: &Path) -> io::Result<()> {
    let new = temp.into_temp_path();
    if !binary.exists() {
        return new.persist(binary).map_err(|error| error.error);
    }
    // Keeping the file has to come before it moves: on Windows it touches the file at its path.
    let kept = new.keep().map_err(|error| error.error)?;
    swap_by_rename(binary, &kept, &aside_path(binary)).inspect_err(|_| {
        if let Err(error) = fs::remove_file(&kept) {
            tracing::debug!(error = %error, "the unused new binary could not be deleted");
        }
    })
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}

fn refused(dir: &Path, error: &io::Error) -> UpdateError {
    tracing::debug!(error = %error, "the install directory cannot be written");
    if error.kind() == io::ErrorKind::PermissionDenied {
        UpdateError::Unwritable {
            dir: dir.to_path_buf(),
        }
    } else {
        UpdateError::Replace {
            dir: dir.to_path_buf(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_installed_binary_is_replaced_and_no_temporary_file_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("yw");
        fs::write(&binary, b"old").unwrap();
        replace(&binary, b"new").unwrap();
        assert_eq!(fs::read(&binary).unwrap(), b"new");
        remove_previous(&binary);
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1, "{names:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&binary).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[test]
    fn the_aside_name_keeps_the_extension() {
        assert_eq!(
            aside_path(Path::new("/opt/yw/yw.exe")),
            PathBuf::from("/opt/yw/yw.old.exe")
        );
        assert_eq!(
            aside_path(Path::new("/opt/yw/yw")),
            PathBuf::from("/opt/yw/yw.old")
        );
    }

    #[test]
    fn the_rename_swap_moves_the_old_binary_aside_and_the_next_start_deletes_it() {
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("yw.exe");
        let new = dir.path().join(".yw-update-1");
        let aside = aside_path(&binary);
        fs::write(&binary, b"old").unwrap();
        fs::write(&aside, b"older still").unwrap();
        fs::write(&new, b"new").unwrap();
        swap_by_rename(&binary, &new, &aside).unwrap();
        assert_eq!(fs::read(&binary).unwrap(), b"new");
        assert_eq!(fs::read(&aside).unwrap(), b"old");
        assert!(!new.exists());
        let other = dir.path().join("dibs.exe");
        let other_new = dir.path().join(".yw-update-2");
        let other_aside = aside_path(&other);
        fs::write(&other, b"old").unwrap();
        fs::write(&other_new, b"new").unwrap();
        swap_by_rename(&other, &other_new, &other_aside).unwrap();
        assert_eq!(fs::read(&other).unwrap(), b"new");
        assert_eq!(other_aside, dir.path().join("dibs.old.exe"));
        remove_previous(&binary);
        assert!(!aside.exists());
        assert!(
            !other_aside.exists(),
            "the start under one name deletes what the other name left aside"
        );
        remove_previous(&binary);
    }

    /// The names of the files in `dir`, sorted.
    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_update_replaces_the_other_name_too_when_it_is_a_file_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let running = dir.path().join("dibs");
        let other = dir.path().join("yw");
        fs::write(&running, b"old").unwrap();
        fs::write(&other, b"old").unwrap();
        let kept = replace_under_both_names(&running, b"new").unwrap();
        assert_eq!(kept, None);
        assert_eq!(fs::read(&running).unwrap(), b"new");
        assert_eq!(fs::read(&other).unwrap(), b"new");
        remove_previous(&running);
        assert_eq!(names_in(dir.path()), ["dibs", "yw"]);
    }

    #[cfg(unix)]
    #[test]
    fn the_other_name_that_links_to_the_running_file_is_left_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let running = dir.path().join("yw");
        let other = dir.path().join("dibs");
        fs::write(&running, b"old").unwrap();
        std::os::unix::fs::symlink("yw", &other).unwrap();
        assert_eq!(replace_under_both_names(&running, b"new").unwrap(), None);
        assert_eq!(fs::read(&running).unwrap(), b"new");
        assert_eq!(fs::read_link(&other).unwrap(), PathBuf::from("yw"));
        assert_eq!(names_in(dir.path()), ["dibs", "yw"]);
    }

    #[test]
    fn a_failure_on_the_other_name_leaves_the_running_file_replaced_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let running = dir.path().join("yw");
        let other = dir.path().join("dibs");
        fs::write(&running, b"old").unwrap();
        fs::write(&other, b"old").unwrap();
        let put = |binary: &Path, bytes: &[u8]| {
            if binary == other {
                Err(UpdateError::Replace {
                    dir: dir.path().to_path_buf(),
                })
            } else {
                replace(binary, bytes)
            }
        };
        let kept = replace_both_with(&running, b"new", &put).unwrap();
        assert_eq!(
            kept,
            Some(UpdateError::OtherName {
                path: other.clone()
            })
        );
        assert_eq!(fs::read(&running).unwrap(), b"new");
        assert_eq!(fs::read(&other).unwrap(), b"old");
    }

    /// The platform's steps, with the older name never made a link.
    const NO_LINK: Steps<'static> = Steps {
        open: &open_file,
        link_over: None,
    };

    #[test]
    fn where_no_link_is_made_the_older_name_alone_gets_a_copy_under_the_own_name() {
        let dir = tempfile::tempdir().unwrap();
        let running = dir.path().join("dibs");
        fs::write(&running, b"the program").unwrap();
        let added = add_own_name_with(&running, &running, &NO_LINK).unwrap();
        assert_eq!(
            added,
            Some(Added {
                path: dir.path().join("yw"),
                older_kept: None,
            }),
            "the program's file is the one added"
        );
        assert_eq!(fs::read(dir.path().join("yw")).unwrap(), b"the program");
        assert!(
            fs::symlink_metadata(&running)
                .unwrap()
                .file_type()
                .is_file(),
            "the older name stays a file of its own"
        );
        assert_eq!(fs::read(&running).unwrap(), b"the program");
        assert_eq!(names_in(dir.path()), ["dibs", "yw"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join("yw"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[test]
    fn an_own_name_already_beside_the_older_one_is_left_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let running = dir.path().join("dibs");
        fs::write(&running, b"the program").unwrap();
        fs::write(dir.path().join("yw"), b"another build").unwrap();
        assert_eq!(add_own_name(&running, &running).unwrap(), None);
        assert_eq!(fs::read(dir.path().join("yw")).unwrap(), b"another build");
        assert!(
            fs::symlink_metadata(&running)
                .unwrap()
                .file_type()
                .is_file()
        );
        assert_eq!(names_in(dir.path()), ["dibs", "yw"]);
    }

    #[test]
    fn an_older_name_that_cannot_become_a_link_leaves_the_own_name_added_and_says_it_stays_a_copy()
    {
        let dir = tempfile::tempdir().unwrap();
        let running = dir.path().join("dibs");
        fs::write(&running, b"the program").unwrap();
        let refuse = |_: &Path, _: &std::ffi::OsStr, _: &Path| -> io::Result<()> {
            Err(io::ErrorKind::PermissionDenied.into())
        };
        let steps = Steps {
            open: &open_file,
            link_over: Some(&refuse),
        };
        let added = add_own_name_with(&running, &running, &steps).unwrap();
        assert_eq!(
            added,
            Some(Added {
                path: dir.path().join("yw"),
                older_kept: Some(UpdateError::OlderNameKept {
                    path: running.clone()
                }),
            })
        );
        assert_eq!(fs::read(dir.path().join("yw")).unwrap(), b"the program");
        assert!(
            fs::symlink_metadata(&running)
                .unwrap()
                .file_type()
                .is_file(),
            "the older name stays a file of its own"
        );
        assert_eq!(names_in(dir.path()), ["dibs", "yw"]);
    }

    #[cfg(unix)]
    #[test]
    fn an_older_name_that_is_a_link_gets_the_own_name_as_a_link_to_the_same_file() {
        let root = tempfile::tempdir().unwrap();
        let tools = root.path().join("tools");
        let bin = root.path().join("bin");
        fs::create_dir_all(&tools).unwrap();
        fs::create_dir_all(&bin).unwrap();
        fs::write(tools.join("dibs"), b"the program").unwrap();
        std::os::unix::fs::symlink("../tools/dibs", bin.join("dibs")).unwrap();
        let added = add_own_name(&bin.join("dibs"), &tools.join("dibs")).unwrap();
        assert_eq!(
            added,
            Some(Added {
                path: bin.join("yw"),
                older_kept: None,
            })
        );
        assert_eq!(
            fs::read_link(bin.join("yw")).unwrap(),
            PathBuf::from("../tools/dibs")
        );
        assert_eq!(
            fs::read_link(bin.join("dibs")).unwrap(),
            PathBuf::from("../tools/dibs"),
            "the link started is left as it is"
        );
        assert_eq!(
            names_in(&tools),
            ["dibs"],
            "nothing is added beside the target"
        );
        assert_eq!(names_in(&bin), ["dibs", "yw"]);
    }

    #[test]
    fn an_older_name_found_that_is_another_program_is_left_and_the_running_file_gets_the_own_name()
    {
        let root = tempfile::tempdir().unwrap();
        let elsewhere = root.path().join("elsewhere");
        let installed = root.path().join("installed");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::create_dir_all(&installed).unwrap();
        fs::write(elsewhere.join("dibs"), b"another program").unwrap();
        fs::write(installed.join("dibs"), b"the program").unwrap();
        let added =
            add_own_name_with(&elsewhere.join("dibs"), &installed.join("dibs"), &NO_LINK).unwrap();
        assert_eq!(added.map(|added| added.path), Some(installed.join("yw")));
        assert_eq!(fs::read(installed.join("yw")).unwrap(), b"the program");
        assert_eq!(names_in(&elsewhere), ["dibs"]);
    }

    #[test]
    fn the_older_name_started_is_the_path_given_else_the_first_on_the_search_path_else_the_running_file()
     {
        let root = tempfile::tempdir().unwrap();
        let file = format!("dibs{}", std::env::consts::EXE_SUFFIX);
        let [empty, second, third] = ["empty", "second", "third"].map(|dir| root.path().join(dir));
        for dir in [&empty, &second, &third] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(second.join(&file), b"the program").unwrap();
        fs::write(third.join(&file), b"the program").unwrap();
        let running = root.path().join("running").join(&file);
        let search = |dirs: &[&PathBuf]| std::env::join_paths(dirs).unwrap().into_string().unwrap();
        let on_path = search(&[&empty, &second, &third]);
        let nowhere = search(&[&empty]);
        let dibs = std::ffi::OsStr::new("dibs");
        assert_eq!(
            started_file(Some(dibs), Some(&on_path), &running),
            second.join(&file),
            "a bare name is the first file of that name on the search path"
        );
        assert_eq!(
            started_file(Some(dibs), Some(&nowhere), &running),
            running,
            "a bare name on no directory of the search path is the running file"
        );
        let given = Path::new("bin").join("dibs");
        assert_eq!(
            started_file(Some(given.as_os_str()), Some(&on_path), &running),
            std::env::current_dir().unwrap().join(&given),
            "a path is taken as given, from the current directory"
        );
        // A directory relative to the current one reaches the temporary directory only where one
        // root holds both; on Windows they may sit on two drives.
        if cfg!(unix) {
            let here = std::env::current_dir().unwrap();
            let relative: PathBuf = here
                .components()
                .skip(1)
                .map(|_| Path::new(".."))
                .chain(
                    second
                        .components()
                        .skip(1)
                        .map(|part| Path::new(part.as_os_str())),
                )
                .collect();
            let found = started_file(Some(dibs), Some(&search(&[&relative])), &running);
            assert!(
                found.is_absolute() && found.is_file(),
                "a relative directory of the search path gives the file from the current directory: {}",
                found.display()
            );
        }
    }

    #[test]
    fn a_swap_whose_second_rename_fails_puts_the_old_binary_back() {
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("yw.exe");
        fs::write(&binary, b"old").unwrap();
        let missing = dir.path().join("no-such-file");
        assert!(swap_by_rename(&binary, &missing, &aside_path(&binary)).is_err());
        assert_eq!(fs::read(&binary).unwrap(), b"old");
        assert!(!aside_path(&binary).exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_this_user_cannot_write_refuses_with_the_install_hint() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let binary = bin.join("yw");
        fs::write(&binary, b"old").unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o555)).unwrap();
        if tempfile::tempfile_in(&bin).is_ok() {
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let refusal = check_writable(&bin).unwrap_err();
        assert!(
            matches!(refusal, UpdateError::Unwritable { .. }),
            "{refusal:?}"
        );
        assert!(refusal.to_string().contains("install script"), "{refusal}");
        assert!(matches!(
            replace(&binary, b"new"),
            Err(UpdateError::Unwritable { .. })
        ));
        assert_eq!(fs::read(&binary).unwrap(), b"old");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_this_user_cannot_write_refuses_the_own_name_before_the_program_is_read() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let dibs = bin.join("dibs");
        fs::write(&dibs, b"the program").unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o555)).unwrap();
        if tempfile::tempfile_in(&bin).is_ok() {
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
            eprintln!("skipped: this user writes a directory whose mode refuses writes");
            return;
        }
        let opened = std::cell::Cell::new(false);
        let open = |path: &Path| {
            opened.set(true);
            open_file(path)
        };
        let steps = Steps {
            open: &open,
            link_over: Some(&link_over),
        };
        let refused = add_own_name_with(&dibs, &dibs, &steps);
        let after = names_in(&bin);
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(refused, Err(UpdateError::OwnName { dir: bin.clone() }));
        assert!(!opened.get(), "the program is not read");
        assert_eq!(after, ["dibs"]);
    }
}
