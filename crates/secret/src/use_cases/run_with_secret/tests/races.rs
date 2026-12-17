//! What another request, or another program, can do between two steps of a run.

use std::sync::Arc;
use std::thread;

use crate::fakes::*;
use crate::ports::*;

use super::*;

#[test]
fn a_rule_revoked_while_its_run_is_prepared_does_not_cover_it() {
    for scope in [Scope::Always, Scope::Task] {
        let machine = Machine::new();
        let host = machine.host(allowing(scope));
        host.run(&deploy()).unwrap();
        let (revoke, key) = (RevokeRule::new(&host.deps), host.keys()[0]);
        machine
            .journal
            .before(JournalKind::Starting, move || revoke.execute(key).unwrap());

        let run = host.run(&deploy());
        assert_eq!(changed(&run), Some(&Changed::Rule), "{scope:?}: {run:?}");
        assert_eq!((host.windows(), host.started()), (1, 1), "{scope:?}");
        not_started(&machine, WhyNot::Changed);
    }
}

#[test]
fn a_run_approved_once_does_not_get_a_value_the_person_did_not_mean() {
    for (replaced, starts) in [
        (two_secrets("another value"), false),
        (
            two_secrets(OLD_VALUE).with_secret(
                crate::model::testing::secret(UNUSED),
                value("another token"),
                OutputKey::from_bytes([7; 32]),
            ),
            true,
        ),
    ] {
        let machine = Machine::new();
        let vault = machine.vault.clone();
        machine
            .journal
            .before(JournalKind::Starting, move || vault.plant(&replaced));
        let host = machine.host(allowing(Scope::Once));
        let run = host.run(&deploy());
        assert_eq!(
            changed(&run),
            (!starts).then_some(&Changed::Secret),
            "{run:?}"
        );
        assert_eq!(host.started(), usize::from(starts));
    }
}

/// Otherwise a rule would be older than the value it covers.
#[test]
fn no_rule_is_kept_over_a_value_that_was_replaced_after_the_person_was_asked() {
    for scope in [Scope::Always, Scope::Task] {
        let machine = Machine::new();
        let vault = machine.vault.clone();
        let host = machine.host(Person {
            authenticator: FakeAuthenticator::new(move |_| {
                vault.plant(&two_secrets("another value"));
                Ok(())
            }),
            ..allowing(scope)
        });
        let run = host.run(&deploy());
        assert_eq!(changed(&run), Some(&Changed::Secret), "{scope:?}: {run:?}");
        assert_eq!((host.started(), host.keys()), (0, Vec::new()), "{scope:?}");
        not_started(&machine, WhyNot::Changed);
    }
}

#[test]
fn a_caller_that_left_before_the_start_gets_no_program_started() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Always));
    host.run(&deploy()).unwrap();
    let withdrawal = Withdrawal::default();
    let caller = withdrawal.clone();
    machine
        .journal
        .before(JournalKind::Starting, move || caller.withdraw());
    let run = host.run_until(&deploy(), &withdrawal);
    assert!(
        matches!(run, Err(SecretError::Declined(Declined::Withdrawn))),
        "{run:?}"
    );
    assert_eq!(host.started(), 1);
    not_started(&machine, WhyNot::Withdrawn);
}

/// Setting a secret takes a fresh key for private output and deletes what was kept. What a run writes
/// after that is for the person to read all the same.
#[test]
fn the_output_of_a_run_that_ends_while_a_secret_is_set_can_be_opened() {
    let machine = Machine::new();
    let (running, over) = (Arc::new(Signal::default()), Arc::new(Signal::default()));
    let (is_running, is_over) = (running.clone(), over.clone());
    let launcher = FakeLauncher::running(machine.files.clone(), move |_| {
        is_running.raise();
        is_over.wait_for(1);
        Outcome {
            ended: Ended::Status(0),
            output: ProgramOutput::default(),
        }
    });
    let host = machine.host_with(allowing(Scope::Once), launcher);
    let vault = host.deps.vault.clone();
    machine.journal.before(JournalKind::SecretSet, move || {
        over.raise();
        vault.lined_up.wait_for(1);
    });

    let ran = thread::scope(|scope| {
        let run = scope.spawn(|| host.run(&deploy()));
        running.wait_for(1);
        host.set(UNUSED).unwrap();
        run.join().unwrap().unwrap()
    });
    OpenOutput::new(&host.deps)
        .execute(ran.run, &Withdrawal::default())
        .unwrap();
    assert_eq!(host.window.shown().len(), 1);
}

/// A place for output in which something happens just before an output is kept.
struct Interrupted {
    inner: Arc<FakeOutputStore>,
    before: Box<dyn Fn() + Send + Sync>,
}

impl OutputStore for Interrupted {
    fn keep(
        &self,
        run: RunId,
        key: &OutputKey,
        output: &ProgramOutput,
    ) -> Result<(), OutputStoreError> {
        (self.before)();
        self.inner.keep(run, key, output)
    }

    fn read(&self, run: RunId, key: &OutputKey) -> Result<ProgramOutput, OutputStoreError> {
        self.inner.read(run, key)
    }

    fn forget_all(&self) -> Result<(), OutputStoreError> {
        self.inner.forget_all()
    }
}

#[test]
fn no_output_is_left_under_a_key_that_a_set_secret_replaced() {
    let machine = Machine::new();
    let host = Arc::new(machine.host(allowing(Scope::Once)));
    let (send, setting) = std::sync::mpsc::channel();
    let setter = host.clone();
    let mut deps = host.deps.clone();
    deps.outputs = Arc::new(Interrupted {
        inner: machine.outputs.clone(),
        before: Box::new(move || {
            let host = setter.clone();
            send.send(thread::spawn(move || host.set(UNUSED))).unwrap();
            setter.deps.vault.lined_up.wait_for(1);
        }),
    });
    let ran = RunWithSecret::new(&deps)
        .execute(&deploy(), None, &Withdrawal::default())
        .unwrap();
    assert!(matches!(ran.output, RanOutput::Kept), "{:?}", ran.output);
    setting.recv().unwrap().join().unwrap().unwrap();
    assert_eq!(machine.outputs.runs(), []);
}
