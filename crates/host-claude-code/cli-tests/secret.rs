//! `yw secret run` as a shell of a session starts it: an approval for this task is tied to the host's
//! process. The host process of `yw secret` is in the test's own process, as in the command line's
//! tests.

#[path = "../../cli/tests/secret/machine.rs"]
mod machine;

use std::sync::Arc;

use yw_secret::model::{Output, Scope};

use crate::support::{PROCESS_VAR, SESSION, SESSION_VAR};
use machine::{Machine, SECRET, allowing, finish};

#[test]
fn a_run_in_a_session_can_be_approved_for_as_long_as_the_hosts_process_lives() {
    let mut machine = Machine::new();
    let window = Arc::new(allowing(Scope::Task, Output::Private));
    machine.ports.approver = window.clone();
    machine.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();
    let env = format!("TOKEN={SECRET}");
    let run = ["run", "--env", &env, "--reason", "why", "--", "./tool"];
    // This process starts the command, as the host's does through a shell.
    let host = std::process::id();
    let in_session = || {
        let mut command = machine.yw(&run);
        command.env(SESSION_VAR, SESSION);
        command.env(PROCESS_VAR, host.to_string());
        finish(command)
    };

    let first = in_session();
    assert!(first.status.success(), "{first:?}");
    let task = window.seen()[0].task.clone().unwrap();
    assert_eq!(task.id.get(), host);
    assert!(in_session().status.success());
    assert_eq!(window.seen().len(), 1, "its rule covers the next run");

    // Outside a session nothing is guessed, and the window offers no task.
    assert_eq!(finish(machine.yw(&run)).status.code(), Some(1));
    assert_eq!(window.seen()[1].task, None);
}
