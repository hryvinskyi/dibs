//! Callers that go away, that stay and say nothing, and that say what is no request.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use yw_secret::model::{Ended, JournalEvent, Outcome, ProgramOutput, WhyNot};
use yw_secret::ports::{LaunchError, LaunchOrder, Launcher};
use yw_secret::wire::{
    Answer, CheckAnswer, ErrorCode, MAX_MESSAGE_BYTES, PROTOCOL, Request, RunOutput,
};

use super::caller::{Caller, framed, written};
use super::machine::{FAILED_AFTER, Machine, OpenWindow};
use super::support::in_time;

#[test]
fn a_caller_that_goes_away_closes_the_window_it_opened_and_nothing_runs() {
    type Leave = fn(&mut Caller);
    let ways: [(&str, Leave); 3] = [
        ("it closes the connection", |caller| {
            caller.stream.shutdown(Shutdown::Both).unwrap();
        }),
        ("it says that it will say nothing more", |caller| {
            caller.stream.shutdown(Shutdown::Write).unwrap();
        }),
        ("it says more than its request", |caller| {
            caller.stream.write_all(b"x").unwrap();
        }),
    ];
    for (way, leave) in ways {
        let mut machine = Machine::new();
        let (window, opens, closes) = OpenWindow::new();
        machine.ports.approver = Arc::new(window);
        machine.home.program("tool", "#!/bin/sh\necho x >started\n");
        let _serving = machine.serve_with_the_secret();
        let mut caller = machine.call();
        caller.greet();
        caller.send(&machine.home.run("tool"));
        opens.recv_timeout(FAILED_AFTER).expect(way);

        leave(&mut caller);

        closes.recv_timeout(FAILED_AFTER).expect(way);
        // A caller that closed its connection does not hear the end of the request, so the journal says it.
        let closed = Instant::now();
        let last = loop {
            let Answer::Log(mut log) = machine.ask(&Request::Log) else {
                panic!("no journal");
            };
            let last = log.entries.pop().unwrap().event;
            if !matches!(last, JournalEvent::Asked(_)) || closed.elapsed() > FAILED_AFTER {
                break last;
            }
            thread::sleep(Duration::from_millis(10));
        };
        let withdrawn = WhyNot::Withdrawn;
        assert!(
            matches!(&last, JournalEvent::Refused { why, .. } if *why == withdrawn),
            "{way}: {last:?}"
        );
        assert!(!machine.home.folder.join("started").exists(), "{way}");
    }
}

#[test]
fn a_caller_that_goes_away_while_its_program_runs_ends_the_program_and_what_that_started() {
    let machine = Machine::new();
    let alive = machine.home.pipe("alive");
    // Both hold the pipe until they end, and nothing else does.
    let script = "#!/bin/bash\nexec 9>alive\nsleep 1000 &\necho up >&9\nwait\n";
    machine.home.program("tool", script);
    let _serving = machine.serve_with_the_secret();
    let mut caller = machine.call();
    caller.greet();
    caller.send(&machine.home.run("tool"));
    let mut alive = in_time(move || {
        let mut alive = BufReader::new(File::open(alive).unwrap());
        let mut line = String::new();
        alive.read_line(&mut line).unwrap();
        assert_eq!(line, "up\n");
        alive
    });

    drop(caller);

    let rest = in_time(move || {
        let mut rest = String::new();
        alive.read_to_string(&mut rest).unwrap();
        rest
    });
    assert_eq!(rest, "");
}

#[test]
fn what_is_no_request_of_this_protocol_is_answered_with_its_code_and_ends_the_connection() {
    let hello = |protocol| written(&Request::Hello { protocol });
    let machine = Machine::new();
    let _serving = machine.serve();
    let too_long = u32::try_from(MAX_MESSAGE_BYTES + 1).unwrap().to_be_bytes();
    let rows = [
        ("no JSON", framed(b"{\"hello\""), ErrorCode::Malformed),
        (
            "a request before the hello",
            written(&Request::List),
            ErrorCode::Malformed,
        ),
        (
            "another protocol",
            hello(PROTOCOL + 1),
            ErrorCode::OtherProtocol,
        ),
        ("too long", too_long.to_vec(), ErrorCode::TooLong),
        (
            "a request that does not wait for the answer to the hello",
            [hello(PROTOCOL), written(&Request::List)].concat(),
            ErrorCode::Malformed,
        ),
    ];
    for (what, bytes, code) in rows {
        let mut caller = machine.call();
        caller.stream.write_all(&bytes).unwrap();
        let Some(Answer::Failed(problem)) = caller.hear() else {
            panic!("{what}");
        };
        assert_eq!(problem.code, code, "{what}");
        assert_eq!(caller.hear(), None, "{what}");
    }
    let again = [
        ("a second hello", hello(PROTOCOL), ErrorCode::Malformed),
        ("too long", too_long.to_vec(), ErrorCode::TooLong),
    ];
    for (what, bytes, code) in again {
        let mut caller = machine.call();
        caller.greet();
        caller.stream.write_all(&bytes).unwrap();
        let Some(Answer::Failed(problem)) = caller.hear() else {
            panic!("{what}");
        };
        assert_eq!(problem.code, code, "{what}");
        assert_eq!(caller.hear(), None, "{what}");
    }
}

/// One byte now and then does not buy more time.
#[test]
fn a_caller_that_does_not_say_its_request_in_time_is_let_go() {
    let mut machine = Machine::new();
    machine.limits.asking = Duration::from_millis(300);
    let _serving = machine.serve();
    let mut caller = machine.call();
    caller.stream.write_all(&[0, 0, 255, 255]).unwrap();
    let mut drips = caller.stream.try_clone().unwrap();
    let over = Arc::new(AtomicBool::new(false));
    let dripping = thread::spawn({
        let over = over.clone();
        move || {
            while !over.load(Ordering::SeqCst) && drips.write_all(b" ").is_ok() {
                thread::sleep(Duration::from_millis(50));
            }
        }
    });
    assert_eq!(caller.hear(), None);
    over.store(true, Ordering::SeqCst);
    dripping.join().unwrap();
}

#[test]
fn a_caller_that_does_not_read_its_answer_in_time_is_let_go() {
    let mut machine = Machine::new();
    machine.limits.answering = Duration::from_millis(300);
    let script = "#!/bin/bash\nhead -c 3000000 /dev/zero\n";
    machine.home.program("tool", script);
    let serving = machine.serve_with_the_secret();
    let mut caller = machine.call();
    caller.greet();
    caller.send(&machine.home.run("tool"));
    // It has begun to answer, and the rest is more than a socket holds.
    let mut header = [0; 4];
    caller.stream.read_exact(&mut header).unwrap();
    let length = u32::from_be_bytes(header) as usize;

    // Its connections are all over before it ends, and it would wait longer for one.
    let before = Instant::now();
    in_time(move || drop(serving));
    assert!(before.elapsed() < Duration::from_secs(5));
    let mut read = Vec::new();
    let _ = caller.stream.read_to_end(&mut read);
    assert!(read.len() < length, "{} of {length}", read.len());
}

#[test]
fn connections_that_only_stay_open_do_not_keep_others_out() {
    let mut machine = Machine::new();
    machine.limits.asking = Duration::from_secs(3600);
    let _serving = machine.serve();
    let _idle: Vec<_> = (0..80)
        .map(|number| {
            let mut caller = machine.call();
            if number % 2 == 0 {
                // It announces a message and leaves it at that.
                let _ = caller.stream.write_all(&[0, 255, 255, 255, b'{']);
            }
            caller
        })
        .collect();
    assert_eq!(
        machine.ask(&Request::List),
        Answer::Secrets { names: vec![] }
    );
}

/// Programs that end at once, until they are to go on until nobody waits for them.
struct Endless {
    endless: AtomicBool,
    started: Mutex<Sender<()>>,
}

impl Launcher for Endless {
    fn launch(&self, order: &LaunchOrder<'_>) -> Result<Outcome, LaunchError> {
        if self.endless.load(Ordering::SeqCst) {
            self.started.lock().unwrap().send(()).unwrap();
            order.withdrawal.wait(FAILED_AFTER);
        }
        Ok(Outcome {
            ended: Ended::Status(0),
            output: ProgramOutput::default(),
        })
    }
}

#[test]
fn however_many_programs_run_there_is_a_place_left_for_the_persons_own_commands() {
    let mut machine = Machine::new();
    let (started, starts) = mpsc::channel();
    let launcher = Arc::new(Endless {
        endless: AtomicBool::new(false),
        started: Mutex::new(started),
    });
    machine.ports.launcher = launcher.clone();
    machine.home.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();
    let request = machine.home.run("tool");
    let Answer::Run(first) = machine.ask(&request) else {
        panic!("it is allowed for always");
    };
    assert!(matches!(first.output, RunOutput::Returned(_)));

    launcher.endless.store(true, Ordering::SeqCst);
    let mut running = Vec::new();
    let refused = loop {
        let mut caller = machine.call();
        caller.greet();
        caller.send(&request);
        if starts.recv_timeout(Duration::from_secs(2)).is_err() {
            break caller.hear();
        }
        running.push(caller);
        assert!(running.len() < 32, "no end to them");
    };
    let Some(Answer::Failed(problem)) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(problem.code, ErrorCode::Busy);
    let answer = machine.ask(&Request::Rules);
    assert!(matches!(&answer, Answer::Rules { rules } if rules.len() == 1));
    let check = Request::Check(machine.home.using("tool", &[], None));
    let Answer::Failed(problem) = machine.ask(&check) else {
        panic!("a check reads files as a run does");
    };
    assert_eq!(problem.code, ErrorCode::Busy);

    drop(running);
    // Their places are free again once the programs ended.
    let before = Instant::now();
    while !matches!(
        machine.ask(&check),
        Answer::Check(CheckAnswer::RunsUnasked { .. })
    ) {
        assert!(before.elapsed() < FAILED_AFTER);
        thread::sleep(Duration::from_millis(10));
    }
}
