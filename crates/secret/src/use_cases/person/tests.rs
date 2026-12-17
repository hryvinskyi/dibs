use std::sync::Arc;
use std::time::Duration;

use time::OffsetDateTime;

use crate::fakes::FixedClock;
use crate::model::Declined;
use crate::ports::Withdrawal;

use super::*;

/// What a window and a prompt share. A late answer is one the adapter should not have given any more.
#[test]
fn an_answer_counts_only_in_time_and_while_the_caller_is_there() {
    let clock = Arc::new(FixedClock::new(OffsetDateTime::UNIX_EPOCH));
    let desk = PersonDesk::new(clock.clone());
    let withdrawal = Withdrawal::default();
    let turn = desk.turn(&withdrawal).unwrap();
    let five_minutes = time::Duration::minutes(5);

    let after = |took: time::Duration| {
        turn.ask(|limit, _| {
            assert_eq!(limit, Duration::from_secs(300));
            clock.advance(took);
            Ok("yes")
        })
    };
    assert_eq!(after(five_minutes), Ok("yes"));
    assert_eq!(
        after(five_minutes + time::Duration::milliseconds(1)),
        Err(Declined::TimedOut)
    );

    let left = turn.ask(|_, withdrawal| {
        withdrawal.withdraw();
        Ok("yes")
    });
    assert_eq!(left, Err(Declined::Withdrawn));
}
