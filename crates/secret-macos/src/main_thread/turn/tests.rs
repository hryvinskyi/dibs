use std::cell::Cell;
use std::sync::mpsc;
use std::time::Duration;

use yw_secret::model::Declined;
use yw_secret::ports::Withdrawal;

use super::{Turn, wait};

const LONG: Duration = Duration::from_secs(30);

/// Both ways an ask ends before its answer, with how long it may last then.
fn ended() -> [(Declined, Duration, Withdrawal); 2] {
    let gone = Withdrawal::default();
    gone.withdraw();
    [
        (Declined::TimedOut, Duration::ZERO, Withdrawal::default()),
        (Declined::Withdrawn, LONG, gone),
    ]
}

#[test]
fn an_answer_in_time_counts_and_leaves_the_window_to_itself() {
    let (give, answer) = mpsc::channel();
    let turn = Turn::new();
    assert!(turn.begin());
    give.send("stored").unwrap();

    let waited = wait(
        &answer,
        &turn,
        || panic!("the window is gone already"),
        LONG,
        &Withdrawal::default(),
    );

    assert_eq!(waited, Ok("stored"));
}

#[test]
fn an_open_window_is_closed_and_what_was_chosen_in_it_then_does_not_count() {
    for (why, limit, withdrawal) in ended() {
        let (give, answer) = mpsc::channel();
        let turn = Turn::new();
        assert!(turn.begin());
        let closed = Cell::new(0);

        // A menu that is open holds the first attempt up.
        let close = || {
            closed.set(closed.get() + 1);
            if closed.get() == 2 {
                give.send("allowed").unwrap();
            }
        };

        assert_eq!(wait(&answer, &turn, close, limit, &withdrawal), Err(why));
        assert_eq!(closed.get(), 2, "it waits until the window is gone");
    }
}

#[test]
fn a_window_whose_turn_has_not_come_never_opens() {
    for (why, limit, withdrawal) in ended() {
        let (_give, answer) = mpsc::channel::<()>();
        let turn = Turn::new();

        let waited = wait(
            &answer,
            &turn,
            || panic!("another window is open"),
            limit,
            &withdrawal,
        );

        assert_eq!(waited, Err(why));
        assert!(!turn.begin());
    }
}

#[test]
fn a_closing_that_comes_late_is_not_meant_for_the_next_window() {
    let turn = Turn::new();
    assert!(!turn.is_open(), "another window may be open now");
    turn.begin();
    assert!(turn.is_open());

    turn.end();

    assert!(!turn.is_open());
}

#[test]
fn nothing_is_allowed_when_the_main_thread_is_gone() {
    let (give, answer) = mpsc::channel::<()>();
    drop(give);

    let waited = wait(&answer, &Turn::new(), || (), LONG, &Withdrawal::default());

    assert_eq!(waited, Err(Declined::Unavailable));
}
