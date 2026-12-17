//! A host process in this one: the real socket, files, programs and processes, and a person, a vault
//! and windows a test is in charge of.

use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use yw_secret::fakes::{
    FakeApprover, FakeAuthenticator, FakeOutputWindow, FakeSecretEntry, FakeVault,
};
use yw_secret::model::{
    AbsolutePath, Approval, Declined, Fixed, Mapping, Mappings, Output, Permissions, ProcessId,
    Reason, RunRequest, Scope, SecretName, SecretValue, UseRequest, UseRequestParts,
};
use yw_secret::ports::{ApprovalAsk, Approver, Withdrawal};
use yw_secret::use_cases::Ports;
use yw_secret::wire::{Answer, Request};
use yw_secret_host::{
    Account, FileBinder, Host, JournalFile, KernelProcesses, Limits, Log, Places, PrivateRuns,
    SealedOutputs, Serving, SystemClock, SystemRandom,
};

use super::caller::{Caller, VALUE};
use super::support::set_bits;

/// How long a test waits for what is to happen at once. It is reached only when a test fails.
pub const FAILED_AFTER: Duration = Duration::from_secs(20);

pub const SECRET: &str = "deploy-token";
pub const REASON: &str = "the reason of the asker";

/// A home directly under `/tmp`: the path of a socket has room for 104 bytes.
pub struct ShortHome {
    _directory: tempfile::TempDir,
    pub path: PathBuf,
    /// Where a test puts its programs.
    pub folder: PathBuf,
}

impl ShortHome {
    pub fn new() -> Self {
        let directory = tempfile::Builder::new()
            .prefix("yw")
            .tempdir_in("/tmp")
            .unwrap();
        let path = directory.path().canonicalize().unwrap();
        let folder = path.join("work");
        fs::create_dir(&folder).unwrap();
        Self {
            _directory: directory,
            path,
            folder,
        }
    }

    pub fn places(&self) -> Places {
        Places::under(&self.path)
    }

    /// Puts an executable file in the folder.
    pub fn program(&self, name: &str, content: &str) {
        let path = self.folder.join(name);
        fs::write(&path, content).unwrap();
        set_bits(&path, 0o755);
    }

    pub fn pipe(&self, name: &str) -> PathBuf {
        let path = self.folder.join(name);
        super::support::make_pipe(&path);
        path
    }

    /// The use of the program `name` in the folder with one secret.
    pub fn using(&self, name: &str, arguments: &[&str], asker: Option<ProcessId>) -> UseRequest {
        let mapping = Mapping {
            variable: "TOKEN".parse().unwrap(),
            secret: SECRET.parse().unwrap(),
        };
        UseRequest::new(UseRequestParts {
            program: format!("./{name}"),
            arguments: arguments.iter().map(|&text| text.to_owned()).collect(),
            folder: AbsolutePath::from_path(&self.folder).unwrap(),
            mappings: Mappings::new([mapping]).unwrap(),
            bind: Vec::new(),
            asker,
        })
        .unwrap()
    }

    pub fn run(&self, name: &str) -> Request {
        run(self.using(name, &[], None))
    }

    /// What is left of runs.
    pub fn runs(&self) -> usize {
        let runs = self.places().open_runs().unwrap();
        fs::read_dir(runs.path()).unwrap().count()
    }
}

pub fn run(request: UseRequest) -> Request {
    Request::Run(RunRequest {
        request,
        reason: Reason::parse(REASON).unwrap(),
        item: Some("acme/widgets#42".parse().unwrap()),
    })
}

/// What was written to a log.
#[derive(Clone, Default)]
pub struct Written(Arc<Mutex<Vec<u8>>>);

impl Write for Written {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Written {
    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

/// What a host process is made of. A test exchanges what it is about, and then has it serve.
pub struct Machine {
    pub home: ShortHome,
    pub ports: Ports,
    pub limits: Limits,
    pub log: Written,
}

impl Machine {
    /// One whose person types [`VALUE`] and allows every run for always, with its output returned.
    pub fn new() -> Self {
        let home = ShortHome::new();
        let places = home.places();
        let account = Account::current().unwrap().with_home(&home.path);
        let random = Arc::new(SystemRandom);
        let ports = Ports {
            vault: Arc::new(FakeVault::default()),
            journal: Arc::new(JournalFile::new(places.clone())),
            binder: Arc::new(FileBinder::new()),
            launcher: Arc::new(PrivateRuns::new(places.clone(), account, random.clone())),
            outputs: Arc::new(SealedOutputs::new(places, random.clone())),
            approver: Arc::new(allowing(Scope::Always, Output::Returned)),
            secret_entry: Arc::new(FakeSecretEntry::typing(SecretValue::parse(VALUE).unwrap())),
            authenticator: Arc::new(FakeAuthenticator::confirming()),
            output_window: Arc::new(FakeOutputWindow::default()),
            processes: Arc::new(KernelProcesses::new()),
            clock: Arc::new(SystemClock),
            random,
        };
        Self {
            home,
            ports,
            limits: Limits::default(),
            log: Written::default(),
        }
    }

    pub fn host(&self) -> Host {
        let log = Log::new(self.log.clone(), Arc::new(SystemClock));
        Host::new(self.ports.clone(), log).with_limits(self.limits)
    }

    pub fn serve(&self) -> Serving {
        self.host().serve(&self.home.places()).unwrap()
    }

    /// Serves, with the secret of [`ShortHome::run`] set.
    pub fn serve_with_the_secret(&self) -> Serving {
        let serving = self.serve();
        assert_eq!(self.ask(&set(SECRET)), Answer::Set { rules_ended: 0 });
        serving
    }

    pub fn call(&self) -> Caller {
        Caller::connect(&self.home.places().socket())
    }

    /// The answer to one request, asked as the command line asks.
    pub fn ask(&self, request: &Request) -> Answer {
        let mut caller = self.call();
        caller.greet();
        caller.send(request);
        caller.hear().unwrap()
    }
}

impl Drop for Machine {
    /// Whatever a test was about, the log of it holds neither the value nor the asker's words.
    fn drop(&mut self) {
        if !thread::panicking() {
            let log = self.log.text();
            assert!(!log.contains(VALUE) && !log.contains(REASON), "{log}");
        }
    }
}

pub fn set(name: &str) -> Request {
    Request::Set {
        name: SecretName::parse(name).unwrap(),
    }
}

/// A person who allows everything for `scope`.
pub fn allowing(scope: Scope, output: Output) -> FakeApprover {
    FakeApprover::new(move |_| {
        Ok(Approval {
            scope,
            fixed: Fixed::All,
            permissions: Permissions {
                output,
                ..Permissions::default()
            },
        })
    })
}

/// An approval window nobody answers. It says when it opens, and when it was closed since the one who
/// asked is gone.
pub struct OpenWindow {
    opened: Mutex<Sender<()>>,
    closed: Mutex<Sender<()>>,
}

impl OpenWindow {
    pub fn new() -> (Self, Receiver<()>, Receiver<()>) {
        let (opened, opens) = mpsc::channel();
        let (closed, closes) = mpsc::channel();
        let window = Self {
            opened: Mutex::new(opened),
            closed: Mutex::new(closed),
        };
        (window, opens, closes)
    }
}

impl Approver for OpenWindow {
    fn approve(
        &self,
        _ask: &ApprovalAsk<'_>,
        _limit: Duration,
        withdrawal: &Withdrawal,
    ) -> Result<Approval, Declined> {
        self.opened.lock().unwrap().send(()).unwrap();
        if withdrawal.wait(FAILED_AFTER) {
            let _ = self.closed.lock().unwrap().send(());
            Err(Declined::Withdrawn)
        } else {
            Err(Declined::TimedOut)
        }
    }
}

/// The process that started this one.
pub fn parent() -> ProcessId {
    ProcessId::new(std::os::unix::process::parent_id()).unwrap()
}
