//! A host process in this one, and `yw` started against it. Its vault and its person are made up.

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use yw_secret::fakes::{
    FakeApprover, FakeAuthenticator, FakeOutputWindow, FakeSecretEntry, FakeVault,
};
use yw_secret::model::{Approval, Fixed, Output as Kept, Scope, SecretValue};
use yw_secret::use_cases::Ports;
use yw_secret_host::{
    Account, FileBinder, Host, JournalFile, KernelProcesses, Log, Places, PrivateRuns,
    SealedOutputs, Serving, SystemClock, SystemRandom,
};

/// How long a test waits for what is to happen at once. It is reached only when a test fails.
pub const FAILED_AFTER: Duration = Duration::from_secs(20);

pub const SECRET: &str = "deploy-token";

/// What the person types in the window, whatever the secret.
pub const VALUE: &str = "made-up value";

/// A home directly under `/tmp`, since the path of a socket has room for 104 bytes, and what the host
/// process over it is made of. A test exchanges what it is about, and then has it serve.
pub struct Machine {
    _directory: tempfile::TempDir,
    pub home: PathBuf,
    /// Where the commands run.
    pub folder: PathBuf,
    pub ports: Ports,
}

impl Machine {
    /// One whose person types [`VALUE`] and allows every run for always, with its output returned.
    pub fn new() -> Self {
        let directory = tempfile::Builder::new()
            .prefix("yw")
            .tempdir_in("/tmp")
            .unwrap();
        let home = directory.path().canonicalize().unwrap();
        let folder = home.join("work");
        fs::create_dir(&folder).unwrap();
        let places = Places::under(&home);
        let account = Account::current().unwrap().with_home(&home);
        let random = Arc::new(SystemRandom);
        let ports = Ports {
            vault: Arc::new(FakeVault::default()),
            journal: Arc::new(JournalFile::new(places.clone())),
            binder: Arc::new(FileBinder::new()),
            launcher: Arc::new(PrivateRuns::new(places.clone(), account, random.clone())),
            outputs: Arc::new(SealedOutputs::new(places, random.clone())),
            approver: Arc::new(allowing(Scope::Always, Kept::Returned)),
            secret_entry: Arc::new(FakeSecretEntry::typing(SecretValue::parse(VALUE).unwrap())),
            authenticator: Arc::new(FakeAuthenticator::confirming()),
            output_window: Arc::new(FakeOutputWindow::default()),
            processes: Arc::new(KernelProcesses::new()),
            clock: Arc::new(SystemClock),
            random,
        };
        Self {
            _directory: directory,
            home,
            folder,
            ports,
        }
    }

    /// Serves until what it gives is dropped.
    pub fn serve(&self) -> Serving {
        let log = Log::new(std::io::sink(), Arc::new(SystemClock));
        Host::new(self.ports.clone(), log)
            .serve(&Places::under(&self.home))
            .unwrap()
    }

    /// Serves, with [`SECRET`] set.
    pub fn serve_with_the_secret(&self) -> Serving {
        let serving = self.serve();
        let set = finish(self.yw(&["set", SECRET]));
        assert!(set.status.success(), "{set:?}");
        serving
    }

    /// Puts an executable file in the folder.
    pub fn program(&self, name: &str, content: &str) {
        let path = self.folder.join(name);
        fs::write(&path, content).unwrap();
        set_bits(&path, 0o755);
    }

    /// `yw secret` with `args` in the folder. It has nothing of this process's environment, which may
    /// be an agent host's, and no input.
    pub fn yw(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_yw"));
        command
            .arg("secret")
            .args(args)
            .current_dir(&self.folder)
            .env_clear()
            .env("HOME", &self.home)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }
}

pub fn set_bits(path: &Path, bits: u32) {
    fs::set_permissions(path, Permissions::from_mode(bits)).unwrap();
}

/// A person who allows everything for `scope`.
pub fn allowing(scope: Scope, output: Kept) -> FakeApprover {
    FakeApprover::new(move |_| {
        Ok(Approval {
            scope,
            fixed: Fixed::All,
            permissions: yw_secret::model::Permissions {
                output,
                ..Default::default()
            },
        })
    })
}

/// What `command` gives. A test whose command hangs fails.
pub fn finish(mut command: Command) -> Output {
    finished(command.spawn().unwrap())
}

/// What the running `child` gives once it ended.
pub fn finished(child: Child) -> Output {
    let (ended, ends) = mpsc::channel();
    thread::spawn(move || ended.send(child.wait_with_output()));
    ends.recv_timeout(FAILED_AFTER)
        .expect("the command ends")
        .unwrap()
}
