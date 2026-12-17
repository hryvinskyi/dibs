//! What is left behind by a step that fails, and what the caller gets of a run.

use std::sync::Arc;

use zeroize::Zeroizing;

use crate::fakes::*;
use crate::model::testing::path;
use crate::ports::*;

use super::*;

/// What a host process and its machine hold after a run whose line of one kind was not written.
#[derive(Debug, PartialEq, Eq)]
struct Held {
    windows: usize,
    authentications: usize,
    rules: usize,
    started: usize,
}

#[test]
fn a_step_whose_line_cannot_be_written_is_not_taken() {
    use JournalKind::{Approved, Asked, Refused, RuleSaved, Starting};
    let held = |windows, authentications| Held {
        windows,
        authentications,
        rules: 0,
        started: 0,
    };
    let cases = [
        (Asked, Scope::Once, held(0, 0)),
        (Approved, Scope::Always, held(1, 1)),
        (Approved, Scope::Task, held(1, 1)),
        (RuleSaved, Scope::Always, held(1, 1)),
        (RuleSaved, Scope::Task, held(1, 1)),
        (Starting, Scope::Once, held(1, 1)),
    ];
    for (kind, scope, expected) in cases {
        let machine = Machine::new();
        machine.journal.fail_at(kind);
        let host = machine.host(allowing(scope));
        let run = host.run(&deploy());
        assert!(
            matches!(run, Err(SecretError::Journal(_))),
            "{kind:?}: {run:?}"
        );
        let found = Held {
            windows: host.windows(),
            authentications: host.authenticator.reasons().len(),
            rules: host.keys().len(),
            started: host.started(),
        };
        assert_eq!(found, expected, "{kind:?}, {scope:?}");
    }

    let machine = Machine::new();
    machine.journal.fail_at(Refused);
    let host = machine.host(Person {
        approver: FakeApprover::declining(Declined::Refused),
        ..allowing(Scope::Once)
    });
    let run = host.run(&deploy());
    assert!(matches!(run, Err(SecretError::Journal(_))), "{run:?}");
}

#[test]
fn a_rule_the_vault_does_not_keep_starts_nothing() {
    let machine = Machine::new();
    let vault = machine.vault.clone();
    machine
        .journal
        .before(JournalKind::RuleSaved, move || vault.fail());
    let host = machine.host(allowing(Scope::Always));
    let run = host.run(&deploy());
    assert!(matches!(run, Err(SecretError::Vault(_))), "{run:?}");
    machine.vault.recover();
    assert_eq!((host.started(), host.keys()), (0, Vec::new()));
    not_started(&machine, WhyNot::VaultUnavailable);
}

#[test]
fn a_file_that_changes_before_the_start_ends_the_run() {
    let machine = Machine::new();
    let files = machine.files.clone();
    let host = machine.host(Person {
        authenticator: FakeAuthenticator::new(move |_| {
            files.write("/work/first.conf", "swapped");
            Ok(())
        }),
        ..allowing(Scope::Once)
    });
    let run = host.run(&deploy());
    assert_eq!(
        changed(&run),
        Some(&Changed::File(path("/work/first.conf"))),
        "{run:?}"
    );
    assert_eq!(host.started(), 0);
    not_started(&machine, WhyNot::Changed);
}

/// A program that writes the value it was given, to each stream, beside other words.
fn telling(machine: &Machine) -> FakeLauncher {
    FakeLauncher::running(machine.files.clone(), |order| {
        let value = order.values.iter().next().unwrap().value.clone();
        let written = |before: &str| CapturedStream {
            bytes: Zeroizing::new(format!("{before} {}", value.expose()).into_bytes()),
            end: StreamEnd::Whole,
        };
        Outcome {
            ended: Ended::Status(7),
            output: ProgramOutput {
                stdout: written("out"),
                stderr: written("err"),
            },
        }
    })
}

#[test]
fn private_output_is_kept_for_the_person_and_the_caller_learns_the_status_alone() {
    let machine = Machine::new();
    let host = machine.host_with(allowing(Scope::Once), telling(&machine));
    let ran = host.run(&deploy()).unwrap();
    assert_eq!(ran.ended, Ended::Status(7));
    assert!(matches!(ran.output, RanOutput::Kept), "{:?}", ran.output);

    let kept = machine
        .outputs
        .read(ran.run, machine.document().output_key())
        .unwrap();
    assert_eq!(*kept.stdout.bytes, format!("out {OLD_VALUE}").into_bytes());
}

#[test]
fn returned_output_comes_stream_by_stream_without_the_values_and_is_not_kept() {
    let machine = Machine::new();
    let host = machine.host_with(loosening(), telling(&machine));
    let ran = host.run(&deploy()).unwrap();
    let RanOutput::Returned(output) = ran.output else {
        panic!("{:?}", ran.output);
    };
    assert_eq!(output.stdout.bytes(), b"out [secret deploy-password]");
    assert_eq!(output.stderr.bytes(), b"err [secret deploy-password]");
    assert_eq!(machine.outputs.runs(), []);
}

/// The program ran, so saying anything else would have it run again.
#[test]
fn a_run_that_is_over_is_told_also_when_its_end_or_its_output_cannot_be_kept() {
    let machine = Machine::new();
    machine.journal.fail_at(JournalKind::Ended);
    machine.outputs.set_failing(true);
    let host = machine.host_with(allowing(Scope::Once), telling(&machine));
    let ran = host.run(&deploy()).unwrap();
    assert_eq!(ran.ended, Ended::Status(7));
    assert!(ran.unrecorded.is_some());
    assert!(
        matches!(ran.output, RanOutput::NotKept(SecretError::Output(_))),
        "{:?}",
        ran.output
    );
}

/// A launcher that starts nothing, for this reason.
struct Unable(fn() -> LaunchError);

impl Launcher for Unable {
    fn launch(&self, _order: &LaunchOrder<'_>) -> Result<Outcome, LaunchError> {
        Err((self.0)())
    }
}

/// What a run answers whose launcher gives `error`.
fn run_unable(machine: &Machine, error: fn() -> LaunchError) -> Result<Ran, SecretError> {
    let host = machine.host(allowing(Scope::Once));
    let mut deps = host.deps.clone();
    deps.launcher = Arc::new(Unable(error));
    RunWithSecret::new(&deps).execute(&deploy(), None, &Withdrawal::default())
}

#[test]
fn a_program_the_system_does_not_start_is_journaled_as_ended() {
    let machine = Machine::new();
    let run = run_unable(&machine, || {
        LaunchError::NotStarted("no more processes".into())
    });
    assert!(matches!(run, Err(SecretError::NotStarted(_))), "{run:?}");
    not_started(&machine, WhyNot::NotStarted);
}

/// Any asker can leave at any moment, so it is nothing that went wrong.
#[test]
fn one_who_leaves_while_the_program_is_made_ready_is_told_from_a_program_that_did_not_start() {
    let machine = Machine::new();
    let run = run_unable(&machine, || LaunchError::Withdrawn);
    assert!(
        matches!(run, Err(SecretError::Declined(Declined::Withdrawn))),
        "{run:?}"
    );
    not_started(&machine, WhyNot::Withdrawn);
}
