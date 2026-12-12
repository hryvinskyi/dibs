use std::path::{Path, PathBuf};

use super::*;

#[test]
fn the_older_file_is_served_only_in_place_of_a_missing_one_of_the_new_name() {
    let rows: [(&str, &[&str], &str, Option<&str>); 4] = [
        (
            "/data/yw.db",
            &["/data/yw.db", "/data/dibs.db"],
            "/data/yw.db",
            None,
        ),
        (
            "/data/yw.db",
            &["/data/dibs.db"],
            "/data/dibs.db",
            Some("/data/yw.db"),
        ),
        ("/data/yw.db", &[], "/data/yw.db", None),
        (
            "/data/custom.db",
            &["/data/dibs.db"],
            "/data/custom.db",
            None,
        ),
    ];
    for (configured, existing, served, in_place_of) in rows {
        let exists = |path: &Path| existing.iter().any(|file| Path::new(file) == path);
        let file = DatabaseFile::in_use(Path::new(configured), exists);
        assert_eq!(
            file.served,
            PathBuf::from(served),
            "{configured} {existing:?}"
        );
        assert_eq!(
            file.in_place_of,
            in_place_of.map(PathBuf::from),
            "{configured} {existing:?}"
        );
    }
}

#[test]
fn a_database_named_after_the_program_has_its_other_name_beside_it() {
    let rows: [(&str, Option<&str>); 3] = [
        ("/data/yw.db", Some("/data/dibs.db")),
        ("/data/dibs.db", Some("/data/yw.db")),
        ("/data/custom.db", None),
    ];
    for (database, other) in rows {
        assert_eq!(
            DatabaseFile::other_name(Path::new(database)),
            other.map(PathBuf::from),
            "{database}"
        );
    }
}
