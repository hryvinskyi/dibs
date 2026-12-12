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

use std::ffi::OsString;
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

/// Whether the older name becomes a link to the program's own name once that is added. Windows
/// starts no program through a link, so there the two names stay files of their own, which an
/// update replaces together.
const OLDER_NAME_BECOMES_LINK: bool = cfg!(unix);

/// Adds the program under its own name beside `running`, the file it runs from with its links
/// resolved, when that file carries the older name and nothing carries the own name beside it: a
/// copy is written under a temporary name and renamed to the own name, then, where links are made,
/// a link to it is renamed over the older name. Anything else is left as it is, at the cost of one
/// look at the own name when the older name is already beside it.
///
/// # Errors
/// [`UpdateError::OwnName`] when the directory cannot be written or a step fails; no temporary
/// file is left, and each name holds a whole program or nothing new.
pub fn add_own_name(running: &Path) -> Result<(), UpdateError> {
    add_own_name_as(running, OLDER_NAME_BECOMES_LINK)
}

/// [`add_own_name`], making the older name a link to the own name or not.
fn add_own_name_as(running: &Path, link: bool) -> Result<(), UpdateError> {
    let older = running
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| program::started_as(stem) == program::OLDER_NAME);
    let Some(own) = other_name_of(running).filter(|_| older) else {
        return Ok(());
    };
    if fs::symlink_metadata(&own).is_ok() {
        return Ok(());
    }
    let dir = directory_of(running)?;
    let failed = |error: io::Error| {
        tracing::debug!(error = %error, "the program could not be added under its own name");
        UpdateError::OwnName { dir: dir.clone() }
    };
    let bytes = fs::read(running).map_err(failed)?;
    let mut temp = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .tempfile_in(&dir)
        .map_err(failed)?;
    temp.write_all(&bytes).map_err(failed)?;
    temp.as_file().sync_all().map_err(failed)?;
    make_executable(temp.path()).map_err(failed)?;
    match temp.persist_noclobber(&own) {
        Ok(_) => {}
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => return Ok(()),
        Err(error) => return Err(failed(error.error)),
    }
    if link {
        let own_name = own.file_name().map(OsString::from).unwrap_or_default();
        link_over(&dir, &own_name, running).map_err(failed)?;
    }
    Ok(())
}

/// Puts a link to `target`, a name in `dir`, in place of `path` in one step: the link is made under
/// a temporary name and renamed over `path`.
#[cfg(unix)]
fn link_over(dir: &Path, target: &std::ffi::OsStr, path: &Path) -> io::Result<()> {
    let link = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .make_in(dir, |temp| std::os::unix::fs::symlink(target, temp))?;
    link.persist(path).map(drop).map_err(|error| error.error)
}

/// No link is made where the platform starts no program through one.
#[cfg(not(unix))]
fn link_over(_dir: &Path, _target: &std::ffi::OsStr, _path: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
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

    #[test]
    fn where_no_link_is_made_the_older_name_alone_gets_a_copy_under_the_own_name() {
        let dir = tempfile::tempdir().unwrap();
        let running = dir.path().join("dibs");
        fs::write(&running, b"the program").unwrap();
        add_own_name_as(&running, false).unwrap();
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
        add_own_name(&running).unwrap();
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
}
