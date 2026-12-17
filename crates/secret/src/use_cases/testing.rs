//! A machine for the use cases' tests: files, processes, a vault and a journal that outlive a host
//! process, and a host process on it with the person a test describes.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use time::OffsetDateTime;

use crate::fakes::*;
use crate::model::testing::{mappings, path, secret};
use crate::model::*;
use crate::ports::*;
use crate::sync::locked;

use super::*;

pub(crate) const COMMAND_LINE: u32 = 300;
pub(crate) const AGENT: u32 = 200;
pub(crate) const OTHER_AGENT: u32 = 400;

/// The secret [`deploy`] uses, what it holds at first, and another one nothing uses.
pub(crate) const USED: &str = "deploy-password";
pub(crate) const OLD_VALUE: &str = "made-up old value";
pub(crate) const UNUSED: &str = "api-token";

/// How long a test waits for what is to happen at once. It is reached only when a test fails.
const FAILED_AFTER: Duration = Duration::from_secs(10);

pub(crate) fn value(text: &str) -> SecretValue {
    SecretValue::parse(text).unwrap()
}

pub(crate) fn process(number: u32) -> ProcessId {
    ProcessId::new(number).unwrap()
}

/// The process of this number, started this many seconds after the first one.
pub(crate) fn identity(number: u32, started: i64) -> ProcessIdentity {
    ProcessIdentity {
        id: process(number),
        started: OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(started),
        program: Some(path("/opt/agent")),
    }
}

/// Counts what happened, for another thread to wait for.
#[derive(Debug, Default)]
pub(crate) struct Signal {
    count: Mutex<usize>,
    raised: Condvar,
}

impl Signal {
    pub(crate) fn raise(&self) {
        *locked(&self.count) += 1;
        self.raised.notify_all();
    }

    /// Waits until it was raised `count` times since it was made.
    pub(crate) fn wait_for(&self, count: usize) {
        let (raised, waited) = self
            .raised
            .wait_timeout_while(locked(&self.count), FAILED_AFTER, |raised| *raised < count)
            .unwrap();
        assert!(!waited.timed_out(), "raised {raised} times, not {count}");
    }
}

type Interruption = Box<dyn FnOnce() + Send>;

/// The journal in memory, with what a test lets happen right before a line of one kind is written.
#[derive(Default)]
pub(crate) struct RiggedJournal {
    inner: FakeJournal,
    failing_at: Mutex<Option<JournalKind>>,
    before: Mutex<Option<(JournalKind, Interruption)>>,
}

impl RiggedJournal {
    /// Lets no line of `kind` be written.
    pub(crate) fn fail_at(&self, kind: JournalKind) {
        *locked(&self.failing_at) = Some(kind);
    }

    /// Does `what` before the next line of `kind`, in the thread that writes it.
    pub(crate) fn before(&self, kind: JournalKind, what: impl FnOnce() + Send + 'static) {
        *locked(&self.before) = Some((kind, Box::new(what)));
    }

    pub(crate) fn fake(&self) -> &FakeJournal {
        &self.inner
    }
}

impl Journal for RiggedJournal {
    fn append(
        &self,
        vault: VaultId,
        key: &JournalKey,
        entry: &JournalEntry,
    ) -> Result<(), JournalUnavailable> {
        let kind = entry.event.kind();
        let interruption = locked(&self.before).take_if(|(at, _)| *at == kind);
        if let Some((_, what)) = interruption {
            what();
        }
        if *locked(&self.failing_at) == Some(kind) {
            return Err(JournalUnavailable("the line was not written".into()));
        }
        self.inner.append(vault, key, entry)
    }

    fn read(&self, vault: VaultId, key: &JournalKey) -> Result<JournalReading, JournalUnavailable> {
        self.inner.read(vault, key)
    }
}

/// What outlives a host process.
#[derive(Clone)]
pub(crate) struct Machine {
    pub(crate) files: Arc<MemoryFiles>,
    pub(crate) vault: Arc<FakeVault>,
    pub(crate) journal: Arc<RiggedJournal>,
    pub(crate) outputs: Arc<FakeOutputStore>,
    pub(crate) processes: Arc<FakeProcesses>,
    pub(crate) clock: Arc<FixedClock>,
    random: Arc<CountingRandom>,
}

impl Machine {
    /// One without a vault. The command line runs under an agent, and another agent runs beside it.
    pub(crate) fn without_vault() -> Self {
        let files = MemoryFiles::default();
        files.write_program("/bin/bash", "bash");
        files.write_program("/work/deploy.sh", "#!/bin/bash\necho done\n");
        files.write("/work/first.conf", "first");
        files.write("/etc/tool.conf", "tool");
        let processes = FakeProcesses::default();
        processes.start(identity(AGENT, 1), None);
        processes.start(identity(OTHER_AGENT, 1), None);
        processes.start(identity(COMMAND_LINE, 2), Some(process(AGENT)));
        Self {
            files: Arc::new(files),
            vault: Arc::default(),
            journal: Arc::default(),
            outputs: Arc::default(),
            processes: Arc::new(processes),
            clock: Arc::new(FixedClock::new(OffsetDateTime::UNIX_EPOCH)),
            random: Arc::default(),
        }
    }

    /// One whose vault holds both secrets and no rule.
    pub(crate) fn new() -> Self {
        let machine = Self::without_vault();
        machine.vault.plant(&two_secrets(OLD_VALUE));
        machine
    }

    pub(crate) fn document(&self) -> VaultDocument {
        self.vault.open().unwrap()
    }

    /// The journal's events, oldest first.
    pub(crate) fn events(&self) -> Vec<JournalEvent> {
        let document = self.document();
        let reading = self
            .journal
            .read(document.id(), document.journal_key())
            .unwrap();
        assert_eq!(reading.chain, ChainState::Holds);
        reading
            .entries
            .into_iter()
            .map(|entry| entry.event)
            .collect()
    }

    pub(crate) fn kinds(&self) -> Vec<JournalKind> {
        self.events().iter().map(JournalEvent::kind).collect()
    }

    /// The `why` of the last event: of a refusal, or of a run whose program did not start.
    pub(crate) fn last_why(&self) -> Option<WhyNot> {
        match self.events().pop()? {
            JournalEvent::Refused { why, .. } => Some(why),
            JournalEvent::Ended {
                how: RunEnd::NotStarted(why),
                ..
            } => Some(why),
            _ => None,
        }
    }

    /// A host process that starts now, whose programs write nothing.
    pub(crate) fn host(&self, person: Person) -> Host {
        let launcher = FakeLauncher::new(self.files.clone());
        self.host_with(person, launcher)
    }

    pub(crate) fn host_with(&self, person: Person, launcher: FakeLauncher) -> Host {
        let approver = Arc::new(person.approver);
        let entry = Arc::new(person.entry);
        let authenticator = Arc::new(person.authenticator);
        let launcher = Arc::new(launcher);
        let window = Arc::new(FakeOutputWindow::default());
        let deps = Dependencies::new(Ports {
            vault: self.vault.clone(),
            journal: self.journal.clone(),
            binder: Arc::new(FakeBinder::new(self.files.clone())),
            launcher: launcher.clone(),
            outputs: self.outputs.clone(),
            approver: approver.clone(),
            secret_entry: entry.clone(),
            authenticator: authenticator.clone(),
            output_window: window.clone(),
            processes: self.processes.clone(),
            clock: self.clock.clone(),
            random: self.random.clone(),
        });
        Host {
            deps,
            approver,
            entry,
            authenticator,
            launcher,
            window,
        }
    }
}

/// A vault that holds both secrets, the used one with this value.
pub(crate) fn two_secrets(used: &str) -> VaultDocument {
    let output_key = || OutputKey::from_bytes([202; 32]);
    VaultDocument::new(
        VaultId::from_bytes([200; 16]),
        JournalKey::from_bytes([201; 32]),
        output_key(),
    )
    .with_secret(secret(USED), value(used), output_key())
    .with_secret(secret(UNUSED), value("made-up token"), output_key())
}

/// How the person answers.
pub(crate) struct Person {
    pub(crate) approver: FakeApprover,
    pub(crate) entry: FakeSecretEntry,
    pub(crate) authenticator: FakeAuthenticator,
}

/// One who lets everything through in this scope, types `new value` and authenticates.
pub(crate) fn allowing(scope: Scope) -> Person {
    Person {
        approver: FakeApprover::allowing(scope),
        entry: FakeSecretEntry::typing(value("new value")),
        authenticator: FakeAuthenticator::confirming(),
    }
}

/// One who lets everything through for always, with the choices that loosen a rule: all but the
/// first argument free, the output returned, the values in the environment.
pub(crate) fn loosening() -> Person {
    Person {
        approver: FakeApprover::new(|_| {
            Ok(Approval {
                scope: Scope::Always,
                fixed: crate::model::testing::first(1),
                permissions: LOOSE,
            })
        }),
        ..allowing(Scope::Always)
    }
}

pub(crate) const LOOSE: Permissions = Permissions {
    delivery: Delivery::Environment,
    output: Output::Returned,
};

/// What comes of a request whose caller stays. One that nobody ever answers is withdrawn in the end, so
/// that its test fails and does not hang.
fn staying<T>(request: impl FnOnce(&Withdrawal) -> T) -> T {
    let withdrawal = Withdrawal::default();
    let caller = withdrawal.clone();
    std::thread::spawn(move || {
        if !caller.wait(FAILED_AFTER) {
            caller.withdraw();
        }
    });
    let answer = request(&withdrawal);
    withdrawal.withdraw();
    answer
}

/// One host process.
pub(crate) struct Host {
    pub(crate) deps: Dependencies,
    pub(crate) approver: Arc<FakeApprover>,
    pub(crate) entry: Arc<FakeSecretEntry>,
    pub(crate) authenticator: Arc<FakeAuthenticator>,
    pub(crate) launcher: Arc<FakeLauncher>,
    pub(crate) window: Arc<FakeOutputWindow>,
}

impl Host {
    /// Runs `request` for a caller that stays.
    pub(crate) fn run(&self, request: &RunRequest) -> Result<Ran, SecretError> {
        staying(|withdrawal| self.run_until(request, withdrawal))
    }

    pub(crate) fn run_until(
        &self,
        request: &RunRequest,
        withdrawal: &Withdrawal,
    ) -> Result<Ran, SecretError> {
        RunWithSecret::new(&self.deps).execute(request, Some(process(COMMAND_LINE)), withdrawal)
    }

    pub(crate) fn set(&self, name: &str) -> Result<SecretStored, SecretError> {
        staying(|withdrawal| SetSecret::new(&self.deps).execute(&secret(name), withdrawal))
    }

    pub(crate) fn rules(&self) -> RulesInForce {
        ListRules::new(&self.deps).execute().unwrap()
    }

    /// The keys of the rules in force, the saved ones first.
    pub(crate) fn keys(&self) -> Vec<OperationKey> {
        let rules = self.rules();
        let for_task = rules.for_task.iter().map(|(_, rule)| rule);
        rules.saved.iter().chain(for_task).map(Rule::key).collect()
    }

    /// How often the approval window opened.
    pub(crate) fn windows(&self) -> usize {
        self.approver.seen().len()
    }

    /// How many programs started.
    pub(crate) fn started(&self) -> usize {
        self.launcher.started().len()
    }
}

/// A run of the script in `/work` for the agent the command line runs under.
pub(crate) fn deploy() -> RunRequest {
    deploy_with(|_| {})
}

pub(crate) fn deploy_with(change: impl FnOnce(&mut UseRequestParts)) -> RunRequest {
    let mut parts = UseRequestParts {
        program: "./deploy.sh".to_owned(),
        arguments: vec!["first.conf".to_owned(), "blue".to_owned()],
        folder: path("/work"),
        mappings: mappings(&[("PASS", USED)]),
        bind: Vec::new(),
        asker: Some(process(AGENT)),
    };
    change(&mut parts);
    RunRequest {
        request: UseRequest::new(parts).unwrap(),
        reason: Reason::parse("the release").unwrap(),
        item: Some(ItemLabel::parse("widgets/7").unwrap()),
    }
}

/// [`deploy`] with another last argument.
pub(crate) fn deploy_to(target: &str) -> RunRequest {
    deploy_with(|parts| parts.arguments[1] = target.to_owned())
}
