//! A token's pause: GitHub is not called under a paused token until the pause ends.

use crate::testing::{ALICE, at};
use crate::tracker::{AllowanceLeft, TokenAllowance};

#[test]
fn a_token_is_paused_until_the_instant_its_pause_ends() {
    let allowance = TokenAllowance {
        paused_until: Some(at(10)),
        pause_repeats: 1,
        ..TokenAllowance::fresh(ALICE)
    };
    assert_eq!(allowance.paused_at(at(9)), Some(at(10)));
    assert_eq!(allowance.paused_at(at(10)), None);
    assert_eq!(TokenAllowance::fresh(ALICE).paused_at(at(0)), None);
}

#[test]
fn a_limit_pauses_the_token_at_least_two_minutes_for_bursts_doubling_each_time_in_a_row() {
    let first = TokenAllowance::fresh(ALICE).paused(at(0), Some(time::Duration::seconds(30)), true);
    assert_eq!(first.paused_until, Some(at(2)));
    assert_eq!(first.pause_repeats, 1);
    let second = first.paused(at(2), Some(time::Duration::seconds(30)), true);
    assert_eq!(second.paused_until, Some(at(6)));
    assert_eq!(second.pause_repeats, 2);
}

/// What an interface said is left: `remaining`, starting again at minute `reset`.
fn left(remaining: Option<u32>, reset: Option<i64>) -> AllowanceLeft {
    AllowanceLeft {
        remaining,
        reset_at: reset.map(at),
    }
}

#[test]
fn an_answered_call_ends_the_run_of_pauses_and_keeps_what_the_answer_said_is_left() {
    let paused = TokenAllowance {
        paused_until: Some(at(10)),
        pause_repeats: 3,
        rest: left(Some(4000), Some(5)),
        graphql: left(Some(4000), Some(5)),
        ..TokenAllowance::fresh(ALICE)
    };
    let answered = paused.answered(AllowanceLeft::default(), left(Some(900), Some(60)));
    assert_eq!(answered.paused_until, None);
    assert_eq!(answered.pause_repeats, 0);
    assert_eq!(
        answered.rest,
        left(Some(4000), Some(5)),
        "a graph answer says nothing of REST, neither what is left nor when it starts again"
    );
    assert_eq!(answered.graphql, left(Some(900), Some(60)));
}

#[test]
fn a_token_is_short_of_graph_points_below_500_until_its_allowance_starts_again() {
    let with = |remaining: u32, reset: Option<i64>| TokenAllowance {
        graphql: left(Some(remaining), reset),
        ..TokenAllowance::fresh(ALICE)
    };
    assert!(with(499, Some(10)).graphql_low(at(0)));
    assert!(!with(500, Some(10)).graphql_low(at(0)), "500 is enough");
    assert!(
        !with(499, Some(10)).graphql_low(at(10)),
        "the allowance started again"
    );
    assert!(with(499, None).graphql_low(at(0)));
    assert!(
        !TokenAllowance {
            rest: left(Some(4000), Some(10)),
            ..with(499, Some(0))
        }
        .graphql_low(at(0)),
        "the graph allowance started again, whenever the REST one does"
    );
    assert!(!TokenAllowance::fresh(ALICE).graphql_low(at(0)));
}

#[test]
fn a_token_is_too_short_to_read_with_below_1000_of_either_allowance_until_that_one_starts_again() {
    let with = |rest: AllowanceLeft, graphql: AllowanceLeft| TokenAllowance {
        rest,
        graphql,
        ..TokenAllowance::fresh(ALICE)
    };
    let rows = [
        (
            "requests below",
            with(left(Some(999), Some(10)), left(Some(4000), Some(10))),
            true,
        ),
        (
            "points below",
            with(left(Some(4000), Some(10)), left(Some(999), Some(10))),
            true,
        ),
        (
            "1000 of each is enough",
            with(left(Some(1000), Some(10)), left(Some(1000), Some(10))),
            false,
        ),
        (
            "the allowance started again",
            with(left(Some(999), Some(0)), AllowanceLeft::default()),
            false,
        ),
        (
            "the REST allowance started again, the graph one starts later",
            with(left(Some(999), Some(0)), left(Some(4000), Some(60))),
            false,
        ),
        (
            "the graph allowance started again, the REST one starts later",
            with(left(Some(4000), Some(60)), left(Some(999), Some(0))),
            false,
        ),
        ("nothing known", TokenAllowance::fresh(ALICE), false),
    ];
    for (case, allowance, low) in rows {
        assert_eq!(allowance.reading_low(at(0)), low, "{case}");
    }
}
