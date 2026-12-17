//! What fails inside the host process: the one who asked is told a code and a sentence, and the log
//! what it takes to find the reason.

use std::fs::File;
use std::io;
use std::sync::{Arc, Mutex};

use yw_secret::fakes::{FakeApprover, FakeJournal, FakeOutputStore, FakeVault};
use yw_secret::model::{Ended, Outcome, Output, ProgramOutput, Scope};
use yw_secret::ports::{LaunchError, LaunchOrder, Launcher};
use yw_secret::wire::{Answer, ErrorCode, Problem, Request, RunOutput};
use yw_secret_host::HostError;

use super::machine::{Machine, SECRET, allowing, set};
use super::support::only_file;

/// A program that does not run: `0` is what becomes of it.
struct Made<F>(F);

impl<F: Fn() -> Result<Outcome, LaunchError> + Send + Sync> Launcher for Made<F> {
    fn launch(&self, _order: &LaunchOrder<'_>) -> Result<Outcome, LaunchError> {
        (self.0)()
    }
}

fn ended() -> Outcome {
    Outcome {
        ended: Ended::Status(0),
        output: ProgramOutput::default(),
    }
}

fn failed(answer: Answer) -> Problem {
    match answer {
        Answer::Failed(problem) => problem,
        other => panic!("{other:?}"),
    }
}

/// The only line written since `before`, whose causes stand in it.
fn line_after(machine: &Machine, before: usize) -> String {
    let text = machine.log.text();
    let new = &text[before..];
    assert_eq!(new.lines().count(), 1, "{new}");
    assert!(new.ends_with('\n'));
    new.to_owned()
}

#[test]
fn a_failure_inside_is_told_without_its_cause_which_is_in_the_log_with_the_kind_of_request() {
    let mut machine = Machine::new();
    let vault = Arc::new(FakeVault::default());
    machine.ports.vault = vault.clone();
    let _serving = machine.serve_with_the_secret();
    assert_eq!(machine.log.text(), "");

    vault.fail();
    let problem = failed(machine.ask(&Request::List));

    assert_eq!(problem.code, ErrorCode::VaultUnavailable);
    let cause = {
        use yw_secret::ports::Vault;
        let error = vault.open().unwrap_err();
        std::error::Error::source(&error).unwrap().to_string()
    };
    assert!(!problem.message.contains(&cause), "{problem:?}");
    let line = line_after(&machine, 0);
    assert!(line.contains(&cause) && line.contains("list"), "{line}");
}

/// Such a program could fill the disk with them, and they say nothing of the host process.
#[test]
fn what_only_the_asker_did_wrong_is_not_in_the_log() {
    let mut machine = Machine::new();
    machine.ports.approver = Arc::new(FakeApprover::declining(yw_secret::model::Declined::Refused));
    machine.home.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();
    for request in [machine.home.run("tool"), machine.home.run("nothing")] {
        failed(machine.ask(&request));
    }
    assert_eq!(machine.log.text(), "");
}

#[test]
fn private_output_that_was_not_kept_is_told_as_lost_and_why_is_in_the_log() {
    let mut machine = Machine::new();
    let outputs = Arc::new(FakeOutputStore::default());
    machine.ports.outputs = outputs.clone();
    machine.ports.launcher = Arc::new(Made(|| Ok(ended())));
    machine.ports.approver = Arc::new(allowing(Scope::Always, Output::Private));
    machine.home.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();
    outputs.set_failing(true);

    let Answer::Run(run) = machine.ask(&machine.home.run("tool")) else {
        panic!("it ran");
    };
    assert_eq!(
        (run.ended, run.output),
        (Ended::Status(0), RunOutput::PrivateLost)
    );
    let line = line_after(&machine, 0);
    assert!(line.contains("the store failed"), "{line}");

    // The old outputs may hold the old value, so that they are still there is worth a line.
    let before = machine.log.text().len();
    assert!(matches!(machine.ask(&set(SECRET)), Answer::Set { .. }));
    let line = line_after(&machine, before);
    assert!(line.contains("the store failed"), "{line}");
}

#[test]
fn an_end_that_the_journal_did_not_take_is_in_the_log_and_the_run_is_answered() {
    let mut machine = Machine::new();
    let journal = Arc::new(FakeJournal::default());
    machine.ports.journal = journal.clone();
    machine.ports.launcher = Arc::new(Made(move || {
        journal.set_failing(true);
        Ok(ended())
    }));
    machine.home.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();
    assert!(matches!(
        machine.ask(&machine.home.run("tool")),
        Answer::Run(_)
    ));
    let line = line_after(&machine, 0);
    assert!(line.contains("the journal failed"), "{line}");
}

/// The path of a file that a program is started with is one of its arguments.
#[test]
fn a_program_that_did_not_start_is_in_the_log_by_the_systems_reason_and_not_by_its_files() {
    let mut machine = Machine::new();
    machine.ports.launcher = Arc::new(Made(|| {
        Err(LaunchError::NotStarted(Box::new(HostError::Io {
            path: "/work/an-argument".into(),
            source: io::Error::other("no space\nleft"),
        })))
    }));
    machine.home.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();
    let problem = failed(machine.ask(&machine.home.run("tool")));
    assert_eq!(problem.code, ErrorCode::NotStarted);
    // Two lines of a cause do not look like two lines of the log.
    let line = line_after(&machine, 0);
    assert!(line.contains("no space") && line.contains("left"), "{line}");
    assert!(!line.contains("an-argument"), "{line}");
}

#[test]
fn a_request_whose_thread_panics_is_answered_and_the_next_one_too() {
    let mut machine = Machine::new();
    let first = Mutex::new(true);
    machine.ports.launcher = Arc::new(Made(move || {
        let is_first = std::mem::replace(&mut *first.lock().unwrap(), false);
        assert!(!is_first, "a made-up fault");
        Ok(ended())
    }));
    machine.home.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();
    let request = machine.home.run("tool");
    assert_eq!(failed(machine.ask(&request)).code, ErrorCode::Internal);
    assert!(line_after(&machine, 0).contains("run"));
    assert!(matches!(machine.ask(&request), Answer::Run(_)));
}

/// Until the person moves the file away, so they have to learn which one it is.
#[test]
fn a_journal_that_grew_too_large_stops_every_run_and_the_answer_names_the_file() {
    let machine = Machine::new();
    machine.home.program("tool", "#!/bin/sh\necho x >started\n");
    let _serving = machine.serve_with_the_secret();
    let journal = only_file(machine.home.places().open_journals().unwrap().path());
    let grown = File::options().write(true).open(&journal).unwrap();
    grown.set_len((256 << 20) + 1).unwrap();

    let problem = failed(machine.ask(&machine.home.run("tool")));

    assert_eq!(problem.code, ErrorCode::JournalUnavailable);
    let path = journal.to_str().unwrap();
    assert!(problem.message.contains(path), "{problem:?}");
    assert!(!machine.home.folder.join("started").exists());

    std::fs::remove_file(&journal).unwrap();
    assert!(matches!(
        machine.ask(&machine.home.run("tool")),
        Answer::Run(_)
    ));
}
