use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::Path;

use yw_secret_host::{Fault, HostError, Places};

use super::support::{Home, bits, in_time, make_pipe, set_bits};

/// What is wrong, when something was refused for what it is.
fn fault<T>(result: Result<T, HostError>) -> Option<Fault> {
    match result {
        Err(HostError::Refused { fault, .. }) => Some(fault),
        _ => None,
    }
}

#[test]
fn what_is_made_is_for_its_user_alone() {
    let home = Home::new();
    let places = home.places();
    let journals = places.open_journals().unwrap();
    journals.open_or_create("one").unwrap();
    journals.create("two").unwrap();

    let mut made = 0;
    let mut above = Vec::from([home.path.clone()]);
    while let Some(directory) = above.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            made += 1;
            if path.is_dir() {
                assert_eq!(bits(&path), 0o700, "{}", path.display());
                above.push(path);
            } else {
                assert_eq!(bits(&path), 0o600, "{}", path.display());
            }
        }
    }
    let above_the_files = journals.path().strip_prefix(&home.path).unwrap();
    assert_eq!(made, above_the_files.components().count() + 2);
}

#[test]
fn nothing_else_is_used_where_a_directory_belongs() {
    type Plant = fn(&Path, &Path);
    let rows: [(&str, Plant, Fault); 4] = [
        (
            "a link to a directory",
            |place, other| symlink(other, place).unwrap(),
            Fault::NotADirectory,
        ),
        (
            "a file",
            |place, _| fs::write(place, "").unwrap(),
            Fault::NotADirectory,
        ),
        (
            "a pipe nobody writes to",
            |place, _| make_pipe(place),
            Fault::NotADirectory,
        ),
        (
            "a directory another user may enter",
            |place, _| {
                fs::create_dir(place).unwrap();
                set_bits(place, 0o701);
            },
            Fault::OpenToOthers,
        ),
    ];
    for (case, plant, expected) in rows {
        let home = Home::new();
        let other = tempfile::tempdir().unwrap();
        let directory = home.places().open_directory().unwrap();
        plant(&directory.path().join("planted"), other.path());
        let found = in_time(move || fault(directory.subdirectory("planted")));
        assert_eq!(found, Some(expected), "{case}");
    }
}

#[test]
fn a_directory_shared_with_other_programs_may_be_read_by_others_and_changed_by_nobody_else() {
    let home = Home::new();
    set_bits(&home.path, 0o755);
    home.places().open_directory().unwrap();

    for bits in [0o770, 0o707] {
        set_bits(&home.path, bits);
        let found = fault(home.places().open_directory());
        assert_eq!(found, Some(Fault::OpenToOthers), "{bits:o}");
    }

    let home = Home::new();
    let shared = home.places().directory().parent().unwrap().to_owned();
    let other = tempfile::tempdir().unwrap();
    fs::create_dir_all(shared.parent().unwrap()).unwrap();
    symlink(other.path(), &shared).unwrap();
    let found = fault(home.places().open_directory());
    assert_eq!(found, Some(Fault::NotADirectory));
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
}

#[test]
fn the_directory_all_places_are_in_is_not_used_when_another_user_may_look_into_it() {
    let home = Home::new();
    let directory = home.places().open_directory().unwrap();
    set_bits(directory.path(), 0o701);
    let found = fault(home.places().open_directory());
    assert_eq!(found, Some(Fault::OpenToOthers));
}

#[test]
fn a_directory_of_another_user_is_not_used() {
    // Both belong to the system, and nothing can be made in either.
    let others = if cfg!(target_os = "macos") {
        "/System"
    } else {
        "/proc"
    };
    let found = fault(Places::under(Path::new(others)).open_directory());
    assert_eq!(found, Some(Fault::OtherOwner));
}

#[test]
fn nothing_else_is_used_where_a_file_belongs() {
    /// A row: the case, what stands in the place of the file, with another file to lead to, and what is
    /// wrong with it.
    type Row = (&'static str, fn(&Path, &Path), Fault);
    let rows: [Row; 6] = [
        (
            "a link to a file",
            |place, other| symlink(other, place).unwrap(),
            Fault::NotAFile,
        ),
        (
            "a link to where a file could be made",
            |place, other| symlink(other.with_extension("new"), place).unwrap(),
            Fault::NotAFile,
        ),
        (
            "another file under a second name",
            |place, other| fs::hard_link(other, place).unwrap(),
            Fault::OtherName,
        ),
        (
            "a pipe nobody writes to",
            |place, _| make_pipe(place),
            Fault::NotAFile,
        ),
        (
            "a directory",
            |place, _| fs::create_dir(place).unwrap(),
            Fault::NotAFile,
        ),
        (
            "a file another user may read",
            |place, _| {
                fs::write(place, "").unwrap();
                set_bits(place, 0o604);
            },
            Fault::OpenToOthers,
        ),
    ];
    for (case, plant, expected) in rows {
        let home = Home::new();
        let directory = home.places().open_directory().unwrap();
        let other = home.path.join("other");
        fs::write(&other, "other").unwrap();
        set_bits(&other, 0o600);
        plant(&directory.path().join("planted"), &other);
        let (to_read, to_write, to_make) = in_time(move || {
            (
                fault(directory.open("planted")),
                fault(directory.open_or_create("planted")),
                directory.create("planted").is_err(),
            )
        });
        assert_eq!(to_read, Some(expected), "{case}, to read");
        assert_eq!(to_write, Some(expected), "{case}, to write");
        assert!(to_make, "{case}, to make");
        assert_eq!(fs::read_to_string(&other).unwrap(), "other", "{case}");
        assert!(!other.with_extension("new").exists(), "{case}");
    }
}

#[test]
fn an_open_directory_stays_the_one_that_was_checked() {
    let home = Home::new();
    let other = tempfile::tempdir().unwrap();
    let directory = home.places().open_directory().unwrap();
    let moved = home.path.join("moved");
    fs::rename(directory.path(), &moved).unwrap();
    symlink(other.path(), directory.path()).unwrap();

    let mut file = directory.create("file").unwrap();
    file.write_all(b"text").unwrap();
    directory.subdirectory("below").unwrap();

    assert_eq!(fs::read(moved.join("file")).unwrap(), b"text");
    assert!(moved.join("below").is_dir());
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
}

#[test]
fn a_name_never_leads_out_of_its_directory() {
    let home = Home::new();
    let directory = home.places().open_directory().unwrap();
    for name in ["", ".", "..", "../planted"] {
        let found = [
            fault(directory.subdirectory(name)),
            fault(directory.open(name)),
            fault(directory.open_or_create(name)),
            fault(directory.create(name)),
        ];
        assert_eq!(found, [Some(Fault::NotAName); 4], "{name:?}");
    }
}
