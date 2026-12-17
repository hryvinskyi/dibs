//! Real programs bound and launched under a home of their own.

use std::collections::BTreeSet;
use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use yw_secret::model::{
    AbsolutePath, BoundUse, CapturedStream, Delivery, Fixed, JournalKey, Mapping, Mappings,
    Outcome, OutputKey, Permissions, RunValues, SecretName, SecretValue, Shape, UseRequest,
    UseRequestParts, VaultDocument, VaultId,
};
use yw_secret::ports::{
    BindProblem, Binder, LaunchError, LaunchOrder, Launcher, Random, Withdrawal,
};
use yw_secret_host::{Account, FileBinder, PrivateRuns, SystemRandom};

use super::support::{Home, example, in_time, is_busy, make_pipe, set_bits, start_written};

/// A variable, the secret it carries and its value.
pub type Given = (&'static str, &'static str, &'static str);

pub const ONE: &[Given] = &[("TOKEN", "deploy-token", "made-up value")];

/// Programs, the folder they are asked for from, and the adapters that bind and launch them.
pub struct Bench {
    pub home: Home,
    pub folder: PathBuf,
    runs: PrivateRuns,
}

/// What is asked for. All arguments are fixed unless `free` says how many from the end are not.
#[derive(Clone)]
pub struct Ask {
    pub program: String,
    pub arguments: Vec<String>,
    pub free: usize,
    pub bind: Vec<PathBuf>,
    pub secrets: Vec<(String, String, String)>,
}

impl Ask {
    pub fn new(program: impl AsRef<Path>, arguments: &[&str]) -> Self {
        Self {
            program: program.as_ref().to_str().unwrap().to_owned(),
            arguments: arguments.iter().map(|&word| word.to_owned()).collect(),
            free: 0,
            bind: Vec::new(),
            secrets: secrets(ONE),
        }
    }

    pub fn given(mut self, given: &[Given]) -> Self {
        self.secrets = secrets(given);
        self
    }

    fn mappings(&self) -> Mappings {
        Mappings::new(self.secrets.iter().map(|(variable, secret, _)| Mapping {
            variable: variable.parse().unwrap(),
            secret: secret.parse().unwrap(),
        }))
        .unwrap()
    }

    pub fn values(&self) -> RunValues {
        let key = || OutputKey::from_bytes([2; 32]);
        let empty = VaultDocument::new(
            VaultId::from_bytes([0; 16]),
            JournalKey::from_bytes([1; 32]),
            key(),
        );
        self.secrets
            .iter()
            .fold(empty, |vault, (_, name, value)| {
                let name = SecretName::parse(name).unwrap();
                vault.with_secret(name, SecretValue::parse(value).unwrap(), key())
            })
            .values_for(&self.mappings())
            .unwrap()
    }
}

fn secrets(given: &[Given]) -> Vec<(String, String, String)> {
    given
        .iter()
        .map(|&(variable, secret, value)| (variable.into(), secret.into(), value.into()))
        .collect()
}

impl Bench {
    pub fn new() -> Arc<Self> {
        // All runs have a folder in one place, so each has an id of its own.
        Self::drawing(Arc::new(SystemRandom))
    }

    /// One whose runs are named by `random`.
    pub fn drawing(random: Arc<dyn Random>) -> Arc<Self> {
        let home = Home::new();
        let folder = home.path.join("work");
        fs::create_dir(&folder).unwrap();
        let account = Account::current().unwrap().with_home(&home.path);
        let runs = PrivateRuns::new(home.places(), account, random);
        Arc::new(Self { home, folder, runs })
    }

    /// Puts a file in the folder, and gives its path.
    pub fn file(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.folder.join(name);
        fs::write(&path, content).unwrap();
        path
    }

    /// Puts an executable file in the folder, and gives its path.
    pub fn program(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.file(name, content);
        set_bits(&path, 0o755);
        path
    }

    /// Puts a copy of the helper program in the folder, under this name.
    pub fn recipient(&self, name: &str) -> PathBuf {
        self.program(name, fs::read(example("recipient")).unwrap())
    }

    /// Puts a pipe in the folder. A program that reads it waits until something writes to it.
    pub fn pipe(&self, name: &str) -> PathBuf {
        let path = self.folder.join(name);
        make_pipe(&path);
        path
    }

    pub fn bind(&self, ask: &Ask) -> Result<BoundUse, BindProblem> {
        let path = |path: &Path| AbsolutePath::from_path(path).unwrap();
        let fixed = match NonZeroUsize::new(ask.arguments.len() - ask.free) {
            Some(count) if ask.free > 0 => Fixed::First(count),
            _ => Fixed::All,
        };
        let shape = Shape {
            fixed,
            bound: ask.bind.iter().map(|file| path(file)).collect(),
        };
        let request = UseRequest::new(UseRequestParts {
            program: ask.program.clone(),
            arguments: ask.arguments.clone(),
            folder: path(&self.folder),
            mappings: ask.mappings(),
            bind: Vec::new(),
            asker: None,
        })
        .unwrap();
        FileBinder::new().bind(&request, &shape)
    }

    pub fn launch(
        &self,
        bound: &BoundUse,
        ask: &Ask,
        delivery: Delivery,
        withdrawal: &Withdrawal,
    ) -> Result<Outcome, LaunchError> {
        let values = ask.values();
        let order = LaunchOrder {
            bound,
            permissions: Permissions {
                delivery,
                ..Permissions::default()
            },
            values: &values,
            withdrawal,
        };
        // It starts copies it has just written, beside other tests that start programs.
        start_written(
            || self.runs.launch(&order),
            |error| match error {
                LaunchError::NotStarted(source) => source.downcast_ref().is_some_and(is_busy),
                LaunchError::Changed(_) | LaunchError::Withdrawn => false,
            },
        )
    }

    /// Binds and launches, and gives what became of it. Only a hang or a problem fails.
    pub fn run(self: &Arc<Self>, ask: &Ask, delivery: Delivery) -> Outcome {
        let (bench, ask) = (self.clone(), ask.clone());
        in_time(move || {
            let bound = bench.bind(&ask).unwrap();
            bench
                .launch(&bound, &ask, delivery, &Withdrawal::default())
                .unwrap()
        })
    }

    /// Launches what was bound, beside the test.
    pub fn start(
        self: &Arc<Self>,
        bound: BoundUse,
        ask: &Ask,
        withdrawal: &Withdrawal,
    ) -> JoinHandle<Result<Outcome, LaunchError>> {
        let (bench, ask, withdrawal) = (self.clone(), ask.clone(), withdrawal.clone());
        thread::spawn(move || bench.launch(&bound, &ask, Delivery::Descriptor, &withdrawal))
    }

    pub fn clear(&self) {
        self.runs.clear().unwrap();
    }

    /// Where the runs have their folders.
    pub fn runs_folder(&self) -> PathBuf {
        self.home.places().open_runs().unwrap().path().to_owned()
    }

    /// Every file and folder of the runs.
    pub fn in_runs(&self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut folders = vec![self.runs_folder()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if fs::symlink_metadata(&path).unwrap().is_dir() {
                    folders.push(path.clone());
                }
                found.push(path);
            }
        }
        found
    }
}

/// The folder for the temporary files of every user, without a link in its path.
pub fn shared_temporary() -> PathBuf {
    fs::canonicalize("/tmp").unwrap()
}

pub fn text(stream: &CapturedStream) -> &str {
    std::str::from_utf8(&stream.bytes).unwrap()
}

/// What the helper reported after `word`, in the order it did.
pub fn reported<'a>(outcome: &'a Outcome, word: &str) -> Vec<&'a str> {
    let errors = text(&outcome.output.stderr);
    assert_eq!(errors, "", "{:?}", outcome.ended);
    text(&outcome.output.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix(word)?.strip_prefix(' '))
        .collect()
}

/// The variables the helper reported.
pub fn variables(outcome: &Outcome) -> BTreeSet<&str> {
    reported(outcome, "variable").into_iter().collect()
}

/// What something writes to the pipe at `path`, waited for.
pub fn read_pipe(path: &Path) -> String {
    let path = path.to_owned();
    in_time(move || fs::read_to_string(path).unwrap())
}

/// Lets go what waits for the pipe at `path`.
pub fn write_pipe(path: &Path, content: &str) {
    let (path, content) = (path.to_owned(), content.to_owned());
    in_time(move || fs::write(path, content).unwrap());
}

/// How the run ended.
pub fn ended(run: JoinHandle<Result<Outcome, LaunchError>>) -> Result<Outcome, LaunchError> {
    in_time(move || run.join().unwrap())
}
