//! The program installed as a file of its own under its older name, `dibs`: run by that name, it
//! adds itself under its own name beside it, and each name gives its own version line.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use assert_cmd::Command;

use crate::support::{status, text};

/// `name` as the platform writes a program's file name.
fn program(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// The built binary, copied into `dir` as `dibs`.
fn installed_as_dibs(dir: &Path) -> PathBuf {
    let dibs = dir.join(program("dibs"));
    fs::copy(env!("CARGO_BIN_EXE_yw"), &dibs).unwrap();
    dibs
}

/// `exe --version`, with directories of its own under `home`.
fn version(exe: &Path, home: &Path) -> Output {
    Command::new(exe)
        .arg("--version")
        .current_dir(home)
        .env("YW_CONFIG_DIR", home.join("config"))
        .env("YW_STATE_DIR", home.join("state"))
        .env_remove("DIBS_CONFIG_DIR")
        .env_remove("DIBS_STATE_DIR")
        .env_remove("YW_LOG")
        .env_remove("DIBS_LOG")
        .timeout(std::time::Duration::from_secs(60))
        .output()
        .unwrap()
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
fn run_as_dibs_alone_it_adds_yw_beside_itself_and_each_name_gives_its_own_version_line() {
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let dibs = installed_as_dibs(&bin);
    let version_line = |name: &str| format!("{name} {}", env!("CARGO_PKG_VERSION"));

    let first = version(&dibs, home.path());
    assert_eq!(status(&first), 0);
    assert_eq!(text(&first.stdout).trim(), version_line("dibs"));
    let yw = bin.join(program("yw"));
    assert!(yw.is_file(), "{:?}", names_in(&bin));
    let by_new_name = version(&yw, home.path());
    assert_eq!(status(&by_new_name), 0);
    assert_eq!(text(&by_new_name.stdout).trim(), version_line("yw"));
    assert_eq!(
        names_in(&bin),
        [program("dibs"), program("yw")],
        "no temporary file is left"
    );
    #[cfg(unix)]
    assert_eq!(
        fs::read_link(&dibs).unwrap(),
        PathBuf::from("yw"),
        "dibs is a link to yw"
    );
    let again = version(&dibs, home.path());
    assert_eq!(status(&again), 0);
    assert_eq!(
        text(&again.stdout).trim(),
        version_line("dibs"),
        "through the link, the name it was run by"
    );
}

#[cfg(unix)]
#[test]
fn in_a_directory_it_cannot_write_dibs_still_runs_and_nothing_changes_there() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let dibs = installed_as_dibs(&bin);
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o555)).unwrap();
    let writable = tempfile::tempfile_in(&bin).is_ok();
    let out = version(&dibs, home.path());
    let after = names_in(&bin);
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!writable, "this test needs a user the directory refuses");
    assert_eq!(status(&out), 0, "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout).trim(),
        format!("dibs {}", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(after, ["dibs"]);
    assert!(
        fs::symlink_metadata(&dibs).unwrap().file_type().is_file(),
        "dibs is left as it was"
    );
}
