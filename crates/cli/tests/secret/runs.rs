//! Runs: whose output and status come back, and how the command says what happened.

use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;
use std::sync::{Arc, Mutex, mpsc};

use yw_secret::fakes::{FakeApprover, FakeOutputWindow};
use yw_secret::model::{Approval, Declined, Fixed, Output, Permissions, Scope};

use crate::machine::{FAILED_AFTER, Machine, allowing, finish, finished};
use crate::support::Said;

/// Writes its value and bytes that are no text to one stream, words without a line's end to the other,
/// and what it finds on its standard input.
const TALKER: &str = "#!/bin/bash\n\
    printf 'one \\377\\033[1m %s\\n' \"$(cat <&\"$YW_SECRET_FD_TOKEN\")\"\n\
    printf 'input <%s>' \"$(cat)\" >&2\n\
    exit 7\n";

#[test]
fn returned_output_comes_back_byte_for_byte_with_the_status_of_the_program() {
    let mut machine = Machine::new();
    let window = Arc::new(allowing(Scope::Always, Output::Returned));
    machine.ports.approver = window.clone();
    machine.program("talker", TALKER);
    let _serving = machine.serve_with_the_secret();

    let mut run = machine
        .run(&[], "./talker")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    // It may be gone before this is written.
    let _ = run.stdin.take().unwrap().write_all(b"piped words");
    let ran = finished(run);

    assert_eq!(ran.status.code(), Some(7), "{ran:?}");
    assert_eq!(ran.stdout, b"one \xff\x1b[1m [secret deploy-token]\n");
    let said = String::from_utf8(ran.stderr).unwrap();
    // What yw says starts on a line of its own.
    assert!(said.contains("input <>\n"), "{said}");
    assert!(said.contains("the program gets no input"), "{said}");
    assert!(
        said.ends_with("yw: The program ended with status 7.\n"),
        "{said}"
    );
    assert!(!said.contains("piped words"), "{said}");
    assert_eq!(window.seen()[0].reason.as_str(), "to deploy");

    let again = Said::of(&finish(machine.run(&["--json"], "./talker")));
    assert_eq!(again.status, 7, "{again:?}");
    assert!(
        !again.err.contains("the program gets no input"),
        "{again:?}"
    );
    let data = again.json();
    assert_eq!(data["ended"]["status"], 7);
    assert_eq!(
        data["output"]["returned"]["stderr"]["bytes"],
        "aW5wdXQgPD4="
    );
}

/// As a script does that starts a service and reports.
#[test]
fn a_program_that_leaves_a_process_behind_with_its_output_loses_nothing_of_it() {
    let machine = Machine::new();
    machine.program("tool", "#!/bin/sh\nsleep 10 2>&- &\necho done\n");
    let _serving = machine.serve_with_the_secret();

    let ran = Said::of(&finish(machine.run(&[], "./tool")));

    assert_eq!((ran.status, ran.out.as_str()), (0, "done\n"), "{ran:?}");
    assert!(
        ran.err.contains("still had its standard output open"),
        "{ran:?}"
    );
    assert!(!ran.err.contains("is cut"), "{ran:?}");
}

#[test]
fn private_output_is_shown_in_a_window_and_the_caller_gets_the_outcome_alone() {
    let mut machine = Machine::new();
    let window = Arc::new(FakeOutputWindow::default());
    machine.ports.output_window = window.clone();
    machine.ports.approver = Arc::new(allowing(Scope::Always, Output::Private));
    machine.program("tool", "#!/bin/sh\necho private words\nexit 3\n");
    let _serving = machine.serve_with_the_secret();

    let ran = Said::of(&finish(machine.run(&[], "./tool")));

    assert_eq!((ran.status, ran.out.as_str()), (3, ""), "{ran:?}");
    let (_, open) = ran.err.split_once("yw secret log --open ").unwrap();
    let run: String = open.chars().take(16).collect();
    let opened = machine.said(&["log", "--open", &run]);
    assert_eq!(opened.status, 0, "{opened:?}");
    let shown = window.shown();
    assert_eq!(shown[0].0.to_string(), run);
    assert_eq!(*shown[0].1.stdout.bytes, b"private words\n");
    for said in [&ran, &opened] {
        assert!(!said.err.contains("private words"), "{said:?}");
        assert!(!said.out.contains("private words"), "{said:?}");
    }
}

#[test]
fn a_refused_run_is_told_from_a_program_that_ended_with_the_same_status() {
    let mut machine = Machine::new();
    machine.ports.approver = Arc::new(FakeApprover::declining(Declined::Refused));
    machine.program("tool", "#!/bin/sh\necho x >started\n");
    let _serving = machine.serve_with_the_secret();

    let refused = Said::of(&finish(machine.run(&[], "./tool")));

    assert_eq!((refused.status, refused.out.as_str()), (1, ""));
    assert_eq!(refused.err, "yw: It was refused.\n");
    let data = Said::of(&finish(machine.run(&["--json"], "./tool"))).json();
    assert_eq!(data["error"]["code"], "refused");
    assert!(!machine.folder.join("started").exists());
}

#[test]
fn a_run_that_waits_for_the_person_says_so() {
    let mut machine = Machine::new();
    let (answer, answers) = mpsc::channel::<()>();
    let answers = Mutex::new(answers);
    machine.ports.approver = Arc::new(FakeApprover::new(move |_| {
        let _ = answers.lock().unwrap().recv_timeout(FAILED_AFTER);
        Ok(Approval {
            scope: Scope::Once,
            fixed: Fixed::All,
            permissions: Permissions::default(),
        })
    }));
    machine.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();

    let mut run = machine.run(&[], "./tool").spawn().unwrap();
    let mut said = BufReader::new(run.stderr.take().unwrap());
    let mut line = String::new();
    said.read_line(&mut line).unwrap();
    assert!(line.contains("approve"), "{line}");
    assert!(run.try_wait().unwrap().is_none(), "it waits");
    answer.send(()).unwrap();
    assert!(finished(run).status.success());
}

/// Nothing is asked of a host process, so there is none here.
#[test]
fn a_command_line_that_names_no_run_is_told_so_with_a_status_of_its_own() {
    let machine = Machine::new();
    let env = "TOKEN=deploy-token";
    let rows: [(&str, &[&str]); 3] = [
        ("no reason", &["run", "--env", env, "--", "./tool"]),
        (
            "a variable for two secrets",
            &[
                "check",
                "--env",
                env,
                "--env",
                "TOKEN=other",
                "--",
                "./tool",
            ],
        ),
        (
            "a file to bind that is not there",
            &["check", "--env", env, "--bind", "nothing", "--", "./tool"],
        ),
    ];
    for (what, args) in rows {
        let said = machine.said(args);
        assert_eq!(said.status, 2, "{what}: {said:?}");
    }
}
