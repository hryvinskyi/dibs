use std::cell::Cell;
use std::future::{pending, poll_fn, ready};
use std::task::Poll;
use std::time::Duration;

use yw_secret::model::Declined;
use yw_secret::ports::Withdrawal;

use super::settle;

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(30);

type Answer = Result<bool, &'static str>;

#[test]
fn only_a_success_confirms() {
    for (answer, expected) in [
        (Ok(true), Ok(())),
        (Ok(false), Err(Declined::Refused)),
        (Err("the system failed"), Err(Declined::Refused)),
    ] {
        let closed = Cell::new(0);

        let settled = settle(
            ready::<Answer>(answer),
            || closed.set(closed.get() + 1),
            LONG,
            LONG,
            &Withdrawal::default(),
        );

        assert_eq!(settled, expected, "{answer:?}");
        assert_eq!(closed.get(), 0, "an answered prompt is gone by itself");
    }
}

#[test]
fn a_success_after_the_limit_or_a_withdrawal_does_not_confirm() {
    let withdrawn = Withdrawal::default();
    withdrawn.withdraw();

    for (limit, withdrawal, expected) in [
        (SHORT, Withdrawal::default(), Declined::TimedOut),
        (LONG, withdrawn, Declined::Withdrawn),
    ] {
        let closed = Cell::new(0);
        // The person's yes was on its way when the prompt was taken away.
        let late = poll_fn(|_| match closed.get() {
            0 => Poll::Pending,
            _ => Poll::Ready(Answer::Ok(true)),
        });

        let settled = settle(
            late,
            || closed.set(closed.get() + 1),
            limit,
            LONG,
            &withdrawal,
        );

        assert_eq!(settled, Err(expected));
        assert_eq!(closed.get(), 1, "the prompt is taken away, once");
    }
}

#[test]
fn a_success_that_was_not_looked_at_before_the_withdrawal_does_not_confirm() {
    let withdrawal = Withdrawal::default();
    let answered = poll_fn(|_| {
        withdrawal.withdraw();
        Poll::Ready(Answer::Ok(true))
    });

    let settled = settle(answered, || (), LONG, LONG, &withdrawal);

    assert_eq!(settled, Err(Declined::Withdrawn));
}

#[test]
fn a_prompt_that_never_answers_is_given_up() {
    let settled = settle(
        pending::<Answer>(),
        || (),
        SHORT,
        SHORT,
        &Withdrawal::default(),
    );

    assert_eq!(settled, Err(Declined::TimedOut));
}
