//! How fast yw writes to the tracker: the wait after a missed write, the pause after a limit, and
//! the order a pass takes its actions in.

use time::Duration;

use crate::ids::{ActionId, MemberId};
use crate::testing::{ALICE, BOB, CAROL};
use crate::tracker::{Waiting, pause_wait, retry_wait, take_turns, writes_left};

#[test]
fn a_missed_write_waits_30_seconds_doubling_each_time_up_to_15_minutes() {
    let rows = [
        (1, Duration::seconds(30)),
        (2, Duration::seconds(60)),
        (5, Duration::seconds(480)),
        (6, Duration::minutes(15)),
        (40, Duration::minutes(15)),
    ];
    for (attempts, wait) in rows {
        assert_eq!(retry_wait(attempts), wait, "after {attempts} attempts");
    }
}

#[test]
fn a_limit_pauses_for_its_wait_at_least_two_minutes_for_bursts_doubling_up_to_an_hour() {
    let rows = [
        // a burst limit that names a short wait still pauses two minutes
        (Some(Duration::seconds(30)), true, 0, Duration::minutes(2)),
        // and one that names a longer wait pauses for it
        (Some(Duration::minutes(5)), true, 0, Duration::minutes(5)),
        // the hourly allowance pauses until it starts again, however soon
        (Some(Duration::seconds(30)), false, 0, Duration::seconds(30)),
        // a limit that names no wait pauses two minutes
        (None, false, 0, Duration::minutes(2)),
        // each pause in a row doubles the last
        (Some(Duration::seconds(30)), true, 2, Duration::minutes(8)),
        // never longer than an hour
        (Some(Duration::minutes(5)), true, 5, Duration::hours(1)),
    ];
    for (retry_after, secondary, repeats, wait) in rows {
        assert_eq!(
            pause_wait(retry_after, secondary, repeats),
            wait,
            "{retry_after:?} {secondary} {repeats}"
        );
    }
}

fn waiting(id: u64, token: MemberId, first: bool) -> Waiting {
    Waiting {
        action: ActionId(id),
        token,
        first,
    }
}

#[test]
fn a_pass_takes_one_action_of_each_token_in_turn_after_the_openings_it_must_find_out_about() {
    let queue = [
        waiting(1, ALICE, false),
        waiting(2, ALICE, false),
        waiting(3, ALICE, false),
        waiting(4, BOB, false),
        waiting(5, CAROL, true),
        waiting(6, BOB, false),
    ];
    let ids = |turns: Vec<ActionId>| turns.into_iter().map(|id| id.0).collect::<Vec<_>>();
    assert_eq!(ids(take_turns(&queue, 40)), [5, 1, 4, 2, 6, 3]);
    assert_eq!(
        ids(take_turns(&queue, 3)),
        [5, 1, 4],
        "no more than the pass takes"
    );
}

#[test]
fn a_token_writes_four_hundred_times_an_hour_whatever_made_the_writes() {
    for (written, left) in [(399, 1), (400, 0), (450, 0)] {
        assert_eq!(writes_left(written), left, "after {written}");
    }
}
