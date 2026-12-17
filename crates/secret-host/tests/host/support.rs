//! What the tests share.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// A home of its own for one test. Its path has no link in it.
pub struct Home {
    _directory: tempfile::TempDir,
    pub path: PathBuf,
}

impl Home {
    pub fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap();
        Self {
            _directory: directory,
            path,
        }
    }

    pub fn places(&self) -> yw_secret_host::Places {
        yw_secret_host::Places::under(&self.path)
    }
}

/// What `work` gives. A test whose work hangs fails.
pub fn in_time<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, answer) = mpsc::channel();
    thread::spawn(move || done.send(work()));
    answer
        .recv_timeout(Duration::from_secs(20))
        .expect("the work neither hangs nor fails")
}

/// What `start` gives, which starts a program this process has just written.
///
/// Linux starts no program that is open for writing, and one another test starts at that moment holds
/// every open file of this process until it runs itself. So `start` is tried again while `is_busy` says
/// that this is what its error is, for a limited time.
pub fn start_written<T, E>(
    mut start: impl FnMut() -> Result<T, E>,
    is_busy: impl Fn(&E) -> bool,
) -> Result<T, E> {
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        match start() {
            Err(error) if is_busy(&error) && Instant::now() < limit => {
                thread::sleep(Duration::from_millis(5));
            }
            done => return done,
        }
    }
}

/// Whether the system did not start a program because it is open for writing.
pub fn is_busy(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::ExecutableFileBusy
}

/// The permission bits of what stands at `path`.
pub fn bits(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

pub fn set_bits(path: &Path, bits: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(bits)).unwrap();
}

pub fn make_pipe(path: &Path) {
    nix::unistd::mkfifo(path, nix::sys::stat::Mode::S_IRWXU).unwrap();
}

/// The only file in the directory `path`.
pub fn only_file(path: &Path) -> PathBuf {
    let files: Vec<_> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    let [file] = files.as_slice() else {
        panic!("one file, not {files:?}");
    };
    file.clone()
}

/// A program of this crate's examples, which are built together with the tests. The folder they are in
/// stands above this test, and how far above depends on the version of cargo.
pub fn example(name: &str) -> PathBuf {
    let test = std::env::current_exe().unwrap();
    test.ancestors()
        .map(|folder| folder.join("examples").join(name))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("the example {name} is built first"))
}
