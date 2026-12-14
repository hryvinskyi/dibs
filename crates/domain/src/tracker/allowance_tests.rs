//! A token's pause: GitHub is not called under a paused token until the pause ends.

use crate::testing::{ALICE, at};
use crate::tracker::TokenAllowance;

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

#[test]
fn an_answered_call_ends_the_run_of_pauses_and_keeps_what_the_answer_said_is_left() {
    let paused = TokenAllowance {
        paused_until: Some(at(10)),
        pause_repeats: 3,
        rest_remaining: Some(4000),
        graphql_remaining: Some(4000),
        ..TokenAllowance::fresh(ALICE)
    };
    let answered = paused.answered(None, Some(900), Some(at(60)));
    assert_eq!(answered.paused_until, None);
    assert_eq!(answered.pause_repeats, 0);
    assert_eq!(
        answered.rest_remaining,
        Some(4000),
        "a graph answer says nothing of REST"
    );
    assert_eq!(answered.graphql_remaining, Some(900));
    assert_eq!(answered.reset_at, Some(at(60)));
}

#[test]
fn a_token_is_short_of_graph_points_below_500_until_its_allowance_starts_again() {
    let with = |left: u32, reset: Option<i64>| TokenAllowance {
        graphql_remaining: Some(left),
        reset_at: reset.map(at),
        ..TokenAllowance::fresh(ALICE)
    };
    assert!(with(499, Some(10)).graphql_low(at(0)));
    assert!(!with(500, Some(10)).graphql_low(at(0)), "500 is enough");
    assert!(
        !with(499, Some(10)).graphql_low(at(10)),
        "the allowance started again"
    );
    assert!(with(499, None).graphql_low(at(0)));
    assert!(!TokenAllowance::fresh(ALICE).graphql_low(at(0)));
}

#[test]
fn a_token_is_too_short_to_read_with_below_1000_of_either_allowance_until_it_starts_again() {
    let with = |rest: Option<u32>, graph: Option<u32>, reset: Option<i64>| TokenAllowance {
        rest_remaining: rest,
        graphql_remaining: graph,
        reset_at: reset.map(at),
        ..TokenAllowance::fresh(ALICE)
    };
    let rows = [
        (
            "requests below",
            with(Some(999), Some(4000), Some(10)),
            true,
        ),
        ("points below", with(Some(4000), Some(999), Some(10)), true),
        (
            "1000 of each is enough",
            with(Some(1000), Some(1000), Some(10)),
            false,
        ),
        (
            "the allowance started again",
            with(Some(999), None, Some(0)),
            false,
        ),
        ("nothing known", TokenAllowance::fresh(ALICE), false),
    ];
    for (case, allowance, low) in rows {
        assert_eq!(allowance.reading_low(at(0)), low, "{case}");
    }
}
