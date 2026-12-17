//! The folders of a run: its private one, and the one for temporary files that the program is told of.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use yw_secret::model::{Delivery, Ended, RunId};
use yw_secret::ports::{LaunchError, Random, RandomUnavailable, Withdrawal};
use yw_secret_host::SystemRandom;

use super::bench::{Ask, Bench, ended, reported, shared_temporary, text};
use super::support::{make_pipe, set_bits};

/// A run whose id the test knows, and what stands in its name among the temporary files of everyone. That
/// is deleted with this.
struct Known {
    id: RunId,
    temporary: PathBuf,
}

impl Known {
    fn new() -> Self {
        let mut id = [0; 8];
        SystemRandom.fill(&mut id).unwrap();
        let id = RunId::from_bytes(id);
        Self {
            id,
            temporary: shared_temporary().join(format!("yw-{id}")),
        }
    }
}

impl Drop for Known {
    fn drop(&mut self) {
        for closed in ["a", "a/b"] {
            let rights = fs::Permissions::from_mode(0o700);
            let _ = fs::set_permissions(self.temporary.join(closed), rights);
        }
        let _ = fs::remove_file(&self.temporary);
        let _ = fs::remove_dir_all(&self.temporary);
    }
}

/// Gives every run the same id.
struct Always(RunId);

impl Random for Always {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        bytes.copy_from_slice(self.0.as_bytes());
        Ok(())
    }
}

/// macOS takes a socket at a path of 104 bytes at most, and programs that keep one among their temporary
/// files choose names of some length.
#[test]
fn a_program_has_a_folder_of_its_own_for_temporary_files_with_room_for_a_socket() {
    let bench = Bench::new();
    bench.recipient("tool");
    let name = "s".repeat(40);
    let outcome = bench.run(
        &Ask::new("./tool", &["listen", &name]),
        Delivery::Descriptor,
    );

    assert_eq!(text(&outcome.output.stderr), "");
    assert_eq!(outcome.ended, Ended::Status(0));
    assert_eq!(reported(&outcome, "rights"), ["700"]);
    let socket = Path::new(reported(&outcome, "listens")[0]);
    assert_eq!(socket.file_name().unwrap(), name.as_str());
    let folder = socket.parent().unwrap();
    assert_eq!(folder.parent(), Some(&*shared_temporary()));
    assert!(!folder.exists(), "it is deleted with the run");
}

#[test]
fn nothing_starts_when_something_stands_where_the_temporary_folder_belongs() {
    type Plant = fn(&Path, &Path);
    let plants: [(&str, Plant); 3] = [
        ("a folder for this user alone", |place, _| {
            fs::create_dir(place).unwrap();
            set_bits(place, 0o700);
        }),
        ("a link to a folder", |place, other| {
            symlink(other, place).unwrap();
        }),
        ("a file", |place, _| fs::write(place, "x").unwrap()),
    ];
    for (what, plant) in plants {
        let known = Known::new();
        let bench = Bench::drawing(Arc::new(Always(known.id)));
        let other = bench.home.path.join("other");
        fs::create_dir(&other).unwrap();
        plant(&known.temporary, &other);
        let ask = Ask::new("/bin/cat", &[]);
        let bound = bench.bind(&ask).unwrap();

        let run = ended(bench.start(bound, &ask, &Withdrawal::default()));

        assert!(
            matches!(run, Err(LaunchError::NotStarted(_))),
            "{what}: {run:?}"
        );
        assert!(
            fs::symlink_metadata(&known.temporary).is_ok(),
            "{what} stays"
        );
        assert_eq!(fs::read_dir(&other).unwrap().count(), 0, "{what}");
        assert_eq!(bench.in_runs(), Vec::<PathBuf>::new(), "{what}");
    }
}

/// Leaves in `folder` what is hard to delete, with a link to `outside`.
fn litter(folder: &Path, outside: &Path) {
    let inner = folder.join("a/b");
    fs::create_dir_all(&inner).unwrap();
    fs::write(inner.join("c"), "x").unwrap();
    symlink(outside, folder.join("link")).unwrap();
    make_pipe(&folder.join("pipe"));
    set_bits(&inner, 0o500);
    set_bits(&folder.join("a"), 0);
}

#[test]
fn what_a_run_left_is_deleted_and_nothing_under_another_name_or_behind_a_link() {
    let bench = Bench::new();
    let kept = bench.file("kept", "colour = blue");
    // As a process leaves them that ended in the middle of a run.
    let [left, linked, of_nobody] = [Known::new(), Known::new(), Known::new()];
    for run in [&left, &linked] {
        let private = bench.runs_folder().join(run.id.to_string());
        fs::create_dir(&private).unwrap();
        litter(&private, &bench.folder);
    }
    fs::write(bench.runs_folder().join("file"), "x").unwrap();
    for run in [&left, &of_nobody] {
        fs::create_dir(&run.temporary).unwrap();
        litter(&run.temporary, &bench.folder);
    }
    symlink(&bench.folder, &linked.temporary).unwrap();

    bench.clear();

    assert_eq!(bench.in_runs(), Vec::<PathBuf>::new());
    for run in [&left, &linked] {
        assert!(fs::symlink_metadata(&run.temporary).is_err());
    }
    assert!(kept.is_file(), "a link led to it");
    assert!(
        of_nobody.temporary.join("link").is_symlink(),
        "no run here had its name"
    );
}
