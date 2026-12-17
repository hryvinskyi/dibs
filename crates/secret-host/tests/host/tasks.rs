//! Rules for a task: whom the host process believes who asks. The process at the other end is known on
//! macOS alone; elsewhere none is believed.

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use time::{Duration, OffsetDateTime};
use yw_secret::fakes::{FakeApprover, FakeProcesses};
use yw_secret::model::{AbsolutePath, Output, ProcessId, ProcessIdentity, Scope};
use yw_secret::ports::Processes;
use yw_secret::wire::{Answer, ErrorCode, Request};

use super::caller::written;
use super::machine::{FAILED_AFTER, Machine, allowing, parent, run};
use super::support::example;

const KNOWN: bool = cfg!(target_os = "macos");

/// A process that this one started, so it is no ancestor of this one.
struct Stranger(Child);

impl Stranger {
    fn start() -> Self {
        let mut command = Command::new(example("wait_for_input"));
        command.stdin(Stdio::piped()).stdout(Stdio::null());
        Self(command.spawn().unwrap())
    }

    fn id(&self) -> ProcessId {
        ProcessId::new(self.0.id()).unwrap()
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A host process whose person allows every run for the task.
fn machine() -> (Machine, Arc<FakeApprover>) {
    let mut machine = Machine::new();
    let window = Arc::new(allowing(Scope::Task, Output::Private));
    machine.ports.approver = window.clone();
    machine.home.program("tool", "#!/bin/sh\n");
    (machine, window)
}

/// Whose task the window offered, one for each time it opened.
fn offered(window: &FakeApprover) -> Vec<Option<ProcessId>> {
    let seen = window.seen().into_iter();
    seen.map(|ask| ask.task.map(|process| process.id)).collect()
}

fn is_run(answer: &Answer) -> bool {
    match answer {
        Answer::Run(_) => true,
        Answer::Failed(problem) if problem.code == ErrorCode::Refused => false,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_task_is_offered_and_covered_for_an_ancestor_of_the_caller_and_for_no_other_process() {
    let (machine, window) = machine();
    let _serving = machine.serve_with_the_secret();
    let stranger = Stranger::start();
    let ask = |asker| machine.ask(&run(machine.home.using("tool", &[], asker)));

    assert_eq!(is_run(&ask(Some(parent()))), KNOWN);
    let first = KNOWN.then(parent);
    assert_eq!(offered(&window), [first]);
    if KNOWN {
        assert!(is_run(&ask(Some(parent()))));
        assert_eq!(offered(&window).len(), 1, "its rule covers the next one");
    }

    // The window offers these no task, so a choice of it is none.
    let before = offered(&window).len();
    assert!(!is_run(&ask(Some(stranger.id()))));
    assert!(!is_run(&ask(None)));
    assert_eq!(offered(&window)[before..], [None, None]);
}

/// A program can hand its connection on, or end while another one holds it.
#[test]
fn a_request_another_process_wrote_than_the_one_that_said_hello_belongs_to_no_task() {
    let (machine, window) = machine();
    let _serving = machine.serve_with_the_secret();
    let request = run(machine.home.using("tool", &[], Some(parent())));
    let file = machine.home.folder.join("request");
    std::fs::write(&file, written(&request)).unwrap();
    let mut caller = machine.call();
    caller.greet();

    // It is a descendant of the process the request names, as this one is.
    let handed_on = std::os::fd::OwnedFd::from(caller.stream.try_clone().unwrap());
    let mut command = Command::new("/bin/cat");
    command.arg(&file).stdout(Stdio::from(handed_on));
    assert!(command.status().unwrap().success());
    // Not before it was looked at: to read makes this process the last one again.
    let limit = Instant::now() + FAILED_AFTER;
    while window.seen().is_empty() {
        assert!(Instant::now() < limit, "nobody is asked");
        thread::sleep(std::time::Duration::from_millis(5));
    }

    assert!(!is_run(&caller.hear().unwrap()));
    assert_eq!(offered(&window), [None]);
}

/// Processes where the number of one is given anew in the moment its ancestors are asked for.
struct Renumbered {
    known: FakeProcesses,
    anew: Mutex<Option<ProcessIdentity>>,
}

impl Processes for Renumbered {
    fn is_ancestor(&self, ancestor: ProcessId, process: ProcessId) -> bool {
        if let Some(anew) = self.anew.lock().unwrap().take() {
            self.known.start(anew, Some(parent()));
        }
        self.known.is_ancestor(ancestor, process)
    }

    fn identify(&self, process: ProcessId) -> Option<ProcessIdentity> {
        self.known.identify(process)
    }
}

#[test]
fn a_caller_whose_number_went_to_another_process_belongs_to_no_task() {
    let identity = |id, second| ProcessIdentity {
        id,
        started: OffsetDateTime::UNIX_EPOCH + Duration::seconds(second),
        program: Some(AbsolutePath::parse("/opt/agent").unwrap()),
    };
    let me = |second| identity(ProcessId::new(std::process::id()).unwrap(), second);
    let rows = [
        ("it is the same process", me(5), None, KNOWN.then(parent)),
        ("after it said hello", me(6), None, None),
        ("while it is looked at", me(5), Some(me(6)), None),
    ];
    for (what, after_hello, anew, task) in rows {
        let (mut machine, window) = machine();
        let processes = Arc::new(Renumbered {
            known: FakeProcesses::default(),
            anew: Mutex::new(anew),
        });
        processes.known.start(identity(parent(), 1), None);
        processes.known.start(me(5), Some(parent()));
        machine.ports.processes = processes.clone();
        let _serving = machine.serve_with_the_secret();
        let mut caller = machine.call();
        caller.greet();
        processes.known.start(after_hello, Some(parent()));
        caller.send(&run(machine.home.using("tool", &[], Some(parent()))));
        assert_eq!(is_run(&caller.hear().unwrap()), task.is_some(), "{what}");
        assert_eq!(offered(&window), [task], "{what}");
    }
}

/// Without it the first look could be at a process that had nothing to do with the request.
#[test]
fn a_request_that_is_there_before_the_hello_was_answered_is_not_taken() {
    let (machine, window) = machine();
    let _serving = machine.serve_with_the_secret();
    let hello = Request::Hello {
        protocol: yw_secret::wire::PROTOCOL,
    };
    let request = run(machine.home.using("tool", &[], Some(parent())));
    let mut caller = machine.call();
    let both = [written(&hello), written(&request)].concat();
    caller.stream.write_all(&both).unwrap();
    assert!(matches!(caller.hear(), Some(Answer::Failed(_))));
    let _ = caller.stream.read(&mut [0]);
    assert_eq!(offered(&window), []);
}
