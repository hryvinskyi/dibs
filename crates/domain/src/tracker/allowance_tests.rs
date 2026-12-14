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
