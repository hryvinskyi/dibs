//! A host process as a process of its own: how it ends, what it says when it does not start, and what
//! it hands on to the programs it starts.

use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use yw_secret::model::SecretName;
use yw_secret::wire::{Answer, ErrorCode, Request, RunOutput};

use super::caller::{Caller, VALUE};
use super::machine::{SECRET, ShortHome, set};
use super::support::{example, in_time};

/// The made-up host process over a home. It ends with this at the latest.
struct Process {
    child: Child,
    _said: BufReader<ChildStdout>,
}

fn command(home: &Path) -> Command {
    let mut command = Command::new(example("made_up_host"));
    command.arg(home);
    command
}

impl Process {
    fn start(mut command: Command) -> Self {
        let streams = [Stdio::piped(), Stdio::piped(), Stdio::piped()];
        let [input, output, errors] = streams;
        command.stdin(input).stdout(output).stderr(errors);
        let mut child = command.spawn().unwrap();
        let mut said = BufReader::new(child.stdout.take().unwrap());
        let (said, line) = in_time(move || {
            let mut line = String::new();
            said.read_line(&mut line).unwrap();
            (said, line)
        });
        assert_eq!(line, "serves\n");
        Self { child, _said: said }
    }

    fn signal(&self, signal: Signal) {
        let id = Pid::from_raw(i32::try_from(self.child.id()).unwrap());
        kill(id, signal).unwrap();
    }

    /// How it ended, and all it wrote to its log.
    fn ended(mut self) -> (ExitStatus, String) {
        let mut errors = self.child.stderr.take().unwrap();
        let input = self.child.stdin.take();
        in_time(move || {
            let mut log = String::new();
            errors.read_to_string(&mut log).unwrap();
            let status = self.child.wait().unwrap();
            drop(input);
            (status, log)
        })
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn ask(home: &ShortHome, request: &Request) -> Answer {
    let mut caller = Caller::connect(&home.places().socket());
    caller.greet();
    caller.send(request);
    caller.hear().unwrap()
}

#[test]
fn a_second_process_over_the_same_places_exits_and_says_why_in_one_line() {
    let home = ShortHome::new();
    let _first = Process::start(command(&home.path));
    let second = command(&home.path).stdin(Stdio::null()).output().unwrap();
    assert_eq!(second.status.code(), Some(1));
    assert_eq!(second.stdout, b"");
    assert_eq!(
        String::from_utf8(second.stderr).unwrap(),
        "another host process runs already\n"
    );
    assert_eq!(
        ask(&home, &Request::List),
        Answer::Secrets { names: vec![] }
    );
}

#[test]
fn a_signal_to_end_ends_the_programs_too_and_leaves_no_socket_and_no_folder() {
    for signal in [Signal::SIGTERM, Signal::SIGINT, Signal::SIGHUP] {
        let home = ShortHome::new();
        let alive = home.pipe("alive");
        let script = "#!/bin/bash\nexec 9>alive\nsleep 1000 &\necho up >&9\nwait\n";
        home.program("tool", script);
        let process = Process::start(command(&home.path));
        ask(&home, &set(SECRET));
        let mut caller = Caller::connect(&home.places().socket());
        caller.greet();
        caller.send(&home.run("tool"));
        let mut alive = in_time(move || {
            let mut alive = BufReader::new(File::open(alive).unwrap());
            let mut line = String::new();
            alive.read_line(&mut line).unwrap();
            assert_eq!(line, "up\n");
            alive
        });
        assert_eq!(home.runs(), 1);

        process.signal(signal);

        let (status, log) = process.ended();
        assert_eq!(status.code(), Some(0), "{signal}: {log}");
        in_time(move || alive.read_to_end(&mut Vec::new()).unwrap());
        assert!(!home.places().socket().exists(), "{signal}");
        assert_eq!(home.runs(), 0, "{signal}");
    }
}

/// What one request has open is never another one's: a descriptor that is handed on by mistake can be
/// the pipe with the value of another run, or the connection of another caller.
///
/// The host process is one of its own here. In the process of the tests, other tests open things too.
#[test]
fn however_much_goes_on_at_once_a_program_gets_its_own_descriptors_and_no_other() {
    let home = ShortHome::new();
    std::fs::copy(example("recipient"), home.folder.join("tool")).unwrap();
    // The one who starts the host process leaves it one more to hand on.
    let mut shell = Command::new("/bin/sh");
    shell.args(["-c", "exec 9</dev/null && exec \"$0\" \"$1\""]);
    shell.arg(example("made_up_host")).arg(&home.path);
    let _process = Process::start(shell);
    ask(&home, &set(SECRET));
    let descriptors = || {
        let answer = ask(&home, &home.run("tool"));
        let Answer::Run(run) = answer else {
            panic!("{answer:?}");
        };
        let RunOutput::Returned(output) = run.output else {
            panic!("{run:?}");
        };
        let said = String::from_utf8(output.stdout.bytes.0.clone()).unwrap();
        let numbers = said
            .lines()
            .filter_map(|line| line.strip_prefix("descriptor "));
        numbers.collect::<Vec<_>>().join(" ")
    };
    // From here on the rule covers each of them.
    assert_eq!(descriptors(), "0 1 2 3");

    let over = AtomicBool::new(false);
    thread::scope(|scope| {
        let comes_and_goes = scope.spawn(|| {
            while !over.load(Ordering::SeqCst) {
                // One after the other, so that they take no seat from those who ask.
                Caller::connect(&home.places().socket()).greet();
            }
        });
        let runners: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| (0..12).map(|_| descriptors()).collect::<Vec<_>>()))
            .collect();
        let found: Vec<_> = runners.into_iter().map(|runner| runner.join()).collect();
        over.store(true, Ordering::SeqCst);
        comes_and_goes.join().unwrap();
        for found in found {
            assert_eq!(found.unwrap(), ["0 1 2 3"; 12]);
        }
    });
}

/// What a killed one left does not keep the next one from its work.
#[test]
fn a_process_that_was_killed_is_followed_by_one_that_clears_what_it_left() {
    let home = ShortHome::new();
    home.program("tool", "#!/bin/sh\necho x\n");
    let first = Process::start(command(&home.path));
    first.signal(Signal::SIGKILL);
    first.ended();
    assert!(home.places().socket().exists());
    let left = home.places().open_runs().unwrap().path().join("left");
    std::fs::create_dir(left).unwrap();

    let _second = Process::start(command(&home.path));

    assert_eq!(home.runs(), 0);
    assert_eq!(
        ask(&home, &Request::List),
        Answer::Secrets { names: vec![] }
    );
}

#[test]
fn a_program_is_started_without_core_files_whatever_the_host_process_was_started_with() {
    let home = ShortHome::new();
    home.program("tool", "#!/bin/sh\necho \"$(ulimit -Sc) $(ulimit -Hc)\"\n");
    let mut shell = Command::new("/bin/sh");
    let script = "ulimit -Sc unlimited && exec \"$0\" \"$1\"";
    shell.args(["-c", script]);
    shell.arg(example("made_up_host")).arg(&home.path);
    let _process = Process::start(shell);
    ask(&home, &set(SECRET));
    let answer = ask(&home, &home.run("tool"));
    let Answer::Run(run) = answer else {
        panic!("{answer:?}");
    };
    let RunOutput::Returned(output) = run.output else {
        panic!("{run:?}");
    };
    assert_eq!(output.stdout.bytes.0, b"0 0\n");
}

/// What a thread panics with can hold anything, a value among it.
#[test]
fn a_thread_that_panics_says_where_and_not_with_what() {
    let home = ShortHome::new();
    let process = Process::start(command(&home.path));
    let broken = Request::Set {
        name: SecretName::parse("broken").unwrap(),
    };
    let Answer::Failed(problem) = ask(&home, &broken) else {
        panic!("its window broke");
    };
    assert_eq!(problem.code, ErrorCode::Internal);
    process.signal(Signal::SIGTERM);
    let (_, log) = process.ended();
    assert!(log.contains("made_up_host.rs:"), "{log}");
    assert!(!log.contains(VALUE) && !log.contains("broke"), "{log}");
}

/// The program is the real one. With an argument it ends before it looks for an account, so nothing of
/// the person's is reached.
#[test]
fn the_host_process_takes_no_argument() {
    for arguments in [&["--help"][..], &["/a/home", "x"]] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_yw-secretd"));
        command.args(arguments).stdin(Stdio::null());
        let output = in_time(move || command.output().unwrap());
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert_eq!(output.stdout, b"");
        let said = String::from_utf8(output.stderr).unwrap();
        assert!(said.contains("takes no arguments"), "{said}");
    }
}
