use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::ErrorKind;
use std::rc::Rc;
use std::time::Instant;

use yw_secret::wire::{self, ErrorCode, MAX_MESSAGE_BYTES, PROTOCOL};

use super::*;

const PATIENCE: Patience = Patience {
    trying: Duration::from_secs(5),
    pause: Duration::from_millis(1),
    greeting: Duration::from_secs(5),
};

/// What the other end does next. When there is no more, it has closed the connection.
#[derive(Clone)]
enum Event {
    Says(Vec<u8>),
    /// Nothing comes for as long as a read may wait.
    Waits,
}

fn says(answer: &Answer) -> Event {
    let message = serde_json::to_vec(answer).unwrap();
    let header = wire::header(message.len()).unwrap();
    Event::Says([header.as_slice(), &message].concat())
}

fn hello() -> Event {
    says(&Answer::Hello { protocol: PROTOCOL })
}

fn problem(code: ErrorCode) -> Problem {
    Problem {
        code,
        message: "words".to_owned(),
    }
}

/// What a connection was used for.
#[derive(Default)]
struct Used {
    written: Vec<u8>,
    /// The last limit of a read.
    limit: Option<Duration>,
}

/// A connection whose other end does what the test says.
struct Played {
    events: VecDeque<Event>,
    /// How many messages the other end takes before it is gone.
    takes: usize,
    used: Rc<RefCell<Used>>,
}

impl Read for Played {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        match self.events.front_mut() {
            None => Ok(0),
            Some(Event::Waits) => {
                assert!(self.used.borrow().limit.is_some(), "it would wait for ever");
                self.events.pop_front();
                Err(ErrorKind::WouldBlock.into())
            }
            Some(Event::Says(bytes)) => {
                let count = bytes.len().min(to.len());
                to[..count].copy_from_slice(&bytes[..count]);
                bytes.drain(..count);
                if bytes.is_empty() {
                    self.events.pop_front();
                }
                Ok(count)
            }
        }
    }
}

impl Write for Played {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.takes == 0 {
            return Err(ErrorKind::BrokenPipe.into());
        }
        self.takes -= 1;
        self.used.borrow_mut().written.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Line for Played {
    fn wait_for(&self, limit: Option<Duration>) -> io::Result<()> {
        self.used.borrow_mut().limit = limit;
        Ok(())
    }
}

/// How one try to reach the host process goes.
#[derive(Clone)]
enum Try {
    Closed(Shut),
    /// A connection on which this happens, and on which this many messages are taken.
    Open(Vec<Event>, usize),
}

/// A door that goes as the test says, one try after the other, and the last one again and again.
struct PlayedDoor {
    tries: Vec<Try>,
    tried: Cell<usize>,
    used: Rc<RefCell<Used>>,
}

impl PlayedDoor {
    fn new(tries: &[Try]) -> Self {
        Self {
            tries: tries.to_vec(),
            tried: Cell::default(),
            used: Rc::default(),
        }
    }

    fn ask(&self, notice: Option<Notice<'_>>) -> Result<Answer, Unanswered> {
        ask(self, PATIENCE, &Request::List, notice)
    }
}

impl Door for PlayedDoor {
    type Line = Played;

    fn open(&self) -> Result<Played, Shut> {
        let number = self.tried.replace(self.tried.get() + 1);
        match self.tries[number.min(self.tries.len() - 1)].clone() {
            Try::Closed(shut) => Err(shut),
            Try::Open(events, takes) => Ok(Played {
                events: events.into(),
                takes,
                used: self.used.clone(),
            }),
        }
    }
}

const NO_SECRETS: Answer = Answer::Secrets { names: Vec::new() };

fn answers() -> Try {
    Try::Open(vec![hello(), says(&NO_SECRETS)], usize::MAX)
}

#[test]
fn a_request_that_did_not_reach_the_host_process_is_tried_again() {
    let rows = [
        ("nobody takes the connection", Try::Closed(Shut::Full)),
        ("it ends at the hello", Try::Open(vec![], usize::MAX)),
        ("it ends before the request", Try::Open(vec![hello()], 1)),
    ];
    for (what, first) in rows {
        let door = PlayedDoor::new(&[first.clone(), first, answers()]);
        assert_eq!(door.ask(None), Ok(NO_SECRETS), "{what}");
        assert_eq!(door.tried.get(), 3, "{what}");
    }
}

/// A program may have run by then, and would run twice.
#[test]
fn a_request_that_was_sent_is_never_sent_again() {
    let after_hello = |event| Try::Open(vec![hello(), event], usize::MAX);
    // One byte too many, and otherwise an answer: JSON may end in spaces.
    let length = MAX_MESSAGE_BYTES + 1;
    let mut too_long = u32::try_from(length).unwrap().to_be_bytes().to_vec();
    too_long.extend(serde_json::to_vec(&NO_SECRETS).unwrap());
    too_long.resize(size_of::<u32>() + length, b' ');
    let cut_off = [&[0, 0, 0, 9], b"{\"sec".as_slice()].concat();
    let rows = [
        ("no answer", Try::Open(vec![hello()], usize::MAX)),
        ("a piece of one", after_hello(Event::Says(cut_off))),
        ("one too long", after_hello(Event::Says(too_long))),
        (
            "no message",
            after_hello(Event::Says(b"\0\0\0\x02{]".to_vec())),
        ),
    ];
    for (what, first) in rows {
        let door = PlayedDoor::new(&[first, answers()]);
        assert_eq!(door.ask(None), Err(Unanswered::Unheard), "{what}");
        assert_eq!(door.tried.get(), 1, "{what}");
    }
}

#[test]
fn what_another_try_would_not_change_is_told_at_once() {
    let untrusted = Shut::Untrusted("/a/path".to_owned());
    let greets_with = |event| Try::Open(vec![event], usize::MAX);
    let silent = Unanswered::NoHost(Shut::Absent);
    let rows = [
        (Try::Closed(Shut::Absent), silent.clone()),
        (Try::Closed(Shut::Barred), Unanswered::NoHost(Shut::Barred)),
        (
            Try::Closed(untrusted.clone()),
            Unanswered::NoHost(untrusted),
        ),
        (
            greets_with(says(&Answer::Failed(problem(ErrorCode::OtherProtocol)))),
            Unanswered::NotTaken(problem(ErrorCode::OtherProtocol)),
        ),
        // One too many is told so at once, and the hello may find the connection closed already.
        (
            Try::Open(vec![says(&Answer::Failed(problem(ErrorCode::Busy)))], 0),
            Unanswered::NotTaken(problem(ErrorCode::Busy)),
        ),
        (greets_with(says(&NO_SECRETS)), silent.clone()),
        (
            greets_with(says(&Answer::Hello {
                protocol: PROTOCOL + 1,
            })),
            silent.clone(),
        ),
        (greets_with(Event::Waits), silent),
    ];
    for (number, (first, expected)) in rows.into_iter().enumerate() {
        let door = PlayedDoor::new(&[first, answers()]);
        assert_eq!(door.ask(None), Err(expected), "row {number}");
        assert_eq!(door.tried.get(), 1, "row {number}");
        let hello = Request::Hello { protocol: PROTOCOL };
        let hello = serde_json::to_vec(&hello).unwrap().len() + size_of::<u32>();
        assert!(door.used.borrow().written.len() <= hello, "row {number}");
    }
}

/// What took the socket's place could send a byte now and then for ever.
#[test]
fn a_greeting_that_comes_too_slowly_is_none() {
    /// How many bytes came so far. The first four announce a message of 2056 bytes.
    struct Dripping(usize);
    impl Read for Dripping {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            std::thread::sleep(Duration::from_millis(2));
            to[0] = if self.0 < 2 { 0 } else { 8 };
            self.0 += 1;
            Ok(1)
        }
    }
    impl Write for Dripping {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Line for Dripping {
        fn wait_for(&self, _limit: Option<Duration>) -> io::Result<()> {
            Ok(())
        }
    }
    struct Open;
    impl Door for Open {
        type Line = Dripping;
        fn open(&self) -> Result<Dripping, Shut> {
            Ok(Dripping(0))
        }
    }
    let patience = Patience {
        greeting: Duration::from_millis(3),
        ..PATIENCE
    };
    let started = Instant::now();
    assert_eq!(
        ask(&Open, patience, &Request::List, None),
        Err(Unanswered::NoHost(Shut::Absent))
    );
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn it_gives_up_when_nobody_takes_a_connection_for_long_enough() {
    let door = PlayedDoor::new(&[Try::Closed(Shut::Full)]);
    let patience = Patience {
        trying: Duration::from_millis(30),
        ..PATIENCE
    };
    let started = Instant::now();
    assert_eq!(
        ask(&door, patience, &Request::List, None),
        Err(Unanswered::NoHost(Shut::Full))
    );
    assert!(door.tried.get() > 1);
    assert!(started.elapsed() < PATIENCE.trying);
}

#[test]
fn an_answer_may_take_any_time_and_the_person_is_told_once_that_it_is_waited_for() {
    let quick = vec![hello(), says(&NO_SECRETS)];
    let slow = vec![hello(), Event::Waits, says(&NO_SECRETS)];
    let some_time = Duration::from_millis(1);
    let rows = [
        ("at once", quick.clone(), some_time, 0),
        ("after a while", slow, some_time, 1),
        ("one that is said in any case", quick, Duration::ZERO, 1),
    ];
    for (what, events, after, times) in rows {
        let said = Cell::new(0);
        let door = PlayedDoor::new(&[Try::Open(events, usize::MAX)]);
        let say = || said.set(said.get() + 1);
        let notice = Notice { after, say: &say };
        assert_eq!(door.ask(Some(notice)), Ok(NO_SECRETS), "{what}");
        assert_eq!(said.get(), times, "{what}");
        if times > 0 {
            assert_eq!(door.used.borrow().limit, None, "{what}");
        }
    }
}
