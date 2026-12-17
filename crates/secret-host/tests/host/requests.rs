//! Each kind of request, from the socket to what does the work and back.

use std::fs;
use std::sync::Arc;

use time::OffsetDateTime;
use yw_secret::fakes::{FakeApprover, FakeOutputWindow, FakeVault};
use yw_secret::model::{
    ChainState, Declined, Ended, JournalEvent, JournalKind, Output, RunId, Scope, StreamEnd,
};
use yw_secret::wire::{
    Answer, CheckAnswer, ErrorCode, Request, ReturnedStream, RunAnswer, RunOutput,
};

use super::caller::{VALUE, names};
use super::machine::{Machine, SECRET, allowing, set};

/// Writes the value as it is, and in two encodings to its other stream.
const TELLTALE: &str = "#!/bin/bash\n\
    value=$(cat <&\"$YW_SECRET_FD_TOKEN\")\n\
    echo \"raw $value.\"\n\
    echo \"coded $(printf %s \"$value\" | base64), $(printf %s \"x$value\" | base64).\" >&2\n\
    exit 7\n";

fn ran(answer: Answer) -> RunAnswer {
    match answer {
        Answer::Run(ran) => ran,
        other => panic!("{other:?}"),
    }
}

fn code(answer: Answer) -> ErrorCode {
    match answer {
        Answer::Failed(problem) => problem.code,
        other => panic!("{other:?}"),
    }
}

fn text(stream: &ReturnedStream) -> &str {
    assert_eq!(stream.end, StreamEnd::Whole);
    std::str::from_utf8(&stream.bytes.0).unwrap()
}

fn check(machine: &Machine, name: &str) -> Answer {
    machine.ask(&Request::Check(machine.home.using(name, &[], None)))
}

#[test]
fn a_value_is_typed_in_the_window_of_the_host_process_and_listed_by_its_name_alone() {
    let mut machine = Machine::new();
    let vault = Arc::new(FakeVault::default());
    machine.ports.vault = vault.clone();
    let _serving = machine.serve();
    assert_eq!(
        machine.ask(&Request::List),
        Answer::Secrets { names: vec![] }
    );

    let before = OffsetDateTime::now_utc();
    assert_eq!(machine.ask(&set(SECRET)), Answer::Set { rules_ended: 0 });
    let after = OffsetDateTime::now_utc();

    let listed = Answer::Secrets {
        names: names(&[SECRET]),
    };
    assert_eq!(machine.ask(&Request::List), listed);
    let kept = yw_secret::ports::Vault::open(&*vault).unwrap();
    assert_eq!(kept.value(&names(&[SECRET])[0]).unwrap().expose(), VALUE);
    let Answer::Log(log) = machine.ask(&Request::Log) else {
        panic!("no journal");
    };
    assert_eq!((log.left_out, log.chain), (0, ChainState::Holds));
    let [entry] = log.entries.as_slice() else {
        panic!("{:?}", log.entries);
    };
    assert_eq!(entry.event.kind(), JournalKind::SecretSet);
    assert!((before..=after).contains(&entry.at), "{}", entry.at);
}

#[test]
fn returned_output_holds_a_mark_for_the_value_and_the_next_like_run_asks_nobody() {
    let mut machine = Machine::new();
    let window = Arc::new(allowing(Scope::Always, Output::Returned));
    machine.ports.approver = window.clone();
    machine.home.program("telltale", TELLTALE);
    let _serving = machine.serve_with_the_secret();

    let runs = [(); 2].map(|()| ran(machine.ask(&machine.home.run("telltale"))));

    for run in &runs {
        assert_eq!(run.ended, Ended::Status(7));
        let RunOutput::Returned(output) = &run.output else {
            panic!("{run:?}");
        };
        assert_eq!(text(&output.stdout), "raw [secret deploy-token].\n");
        let coded = text(&output.stderr);
        assert_eq!(coded.matches("[secret deploy-token]").count(), 2, "{coded}");
    }
    assert_eq!(window.seen().len(), 1);
    assert_ne!(runs[0].run, runs[1].run, "two runs have two ids");
    assert_eq!(machine.home.runs(), 0);
}

#[test]
fn a_rule_is_told_by_a_check_listed_counted_for_its_item_and_ended_by_its_key() {
    let machine = Machine::new();
    machine.home.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();
    assert_eq!(
        check(&machine, "tool"),
        Answer::Check(CheckAnswer::WouldAsk)
    );
    ran(machine.ask(&machine.home.run("tool")));

    let Answer::Rules { rules } = machine.ask(&Request::Rules) else {
        panic!("no rules");
    };
    let [rule] = rules.as_slice() else {
        panic!("{rules:?}");
    };
    assert_eq!(rule.program.as_path(), machine.home.folder.join("tool"));
    let key = rule.key;
    let covered = Answer::Check(CheckAnswer::RunsUnasked { key });
    assert_eq!(check(&machine, "tool"), covered);
    let item = "acme/widgets#42".parse().unwrap();
    let Answer::Summary(summary) = machine.ask(&Request::Summary { item }) else {
        panic!("no summary");
    };
    assert_eq!(summary.summary.counts[&JournalKind::Starting], 1);
    assert!(summary.summary.keys.contains(&key));

    assert_eq!(machine.ask(&Request::Revoke { key }), Answer::Revoked);
    assert_eq!(
        check(&machine, "tool"),
        Answer::Check(CheckAnswer::WouldAsk)
    );
    let Answer::Check(CheckAnswer::CannotRun(problem)) = check(&machine, "nothing") else {
        panic!("a program that is not there");
    };
    assert_eq!(problem.code, ErrorCode::CannotBind);
}

#[test]
fn private_output_is_shown_in_the_window_of_the_host_process_and_never_told_to_the_caller() {
    let mut machine = Machine::new();
    let window = Arc::new(FakeOutputWindow::default());
    machine.ports.output_window = window.clone();
    machine.ports.approver = Arc::new(allowing(Scope::Always, Output::Private));
    machine
        .home
        .program("tool", "#!/bin/sh\necho private words\nexit 3\n");
    let _serving = machine.serve_with_the_secret();

    let ran = ran(machine.ask(&machine.home.run("tool")));
    // All there is: an id, a status and a word that there is something to open.
    let expected = RunAnswer {
        run: ran.run,
        ended: Ended::Status(3),
        output: RunOutput::Private,
    };
    assert_eq!(ran, expected);

    let run = ran.run;
    assert_eq!(
        machine.ask(&Request::OpenOutput { run }),
        Answer::OutputShown
    );
    let shown = window.shown();
    assert_eq!(shown[0].0, run);
    assert_eq!(*shown[0].1.stdout.bytes, b"private words\n");

    let other = RunId::from_bytes([9; 8]);
    let absent = machine.ask(&Request::OpenOutput { run: other });
    assert_eq!(code(absent), ErrorCode::UnknownOutput);
    let outputs = machine.home.places().open_outputs().unwrap();
    let file = super::support::only_file(outputs.path());
    fs::write(&file, "damaged").unwrap();
    let damaged = machine.ask(&Request::OpenOutput { run });
    assert_eq!(code(damaged), ErrorCode::UnreadableOutput);
    assert_eq!(window.shown().len(), 1);
}

#[test]
fn a_refusal_comes_back_as_one_and_nothing_runs() {
    let mut machine = Machine::new();
    machine.ports.approver = Arc::new(FakeApprover::declining(Declined::Refused));
    machine.home.program("tool", "#!/bin/sh\necho x >started\n");
    let _serving = machine.serve_with_the_secret();

    assert_eq!(
        code(machine.ask(&machine.home.run("tool"))),
        ErrorCode::Refused
    );

    assert!(!machine.home.folder.join("started").exists());
    let Answer::Log(log) = machine.ask(&Request::Log) else {
        panic!("no journal");
    };
    let last = log.entries.last().unwrap();
    assert!(
        matches!(last.event, JournalEvent::Refused { .. }),
        "{last:?}"
    );
}
