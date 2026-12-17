use std::num::NonZeroUsize;

use crate::model::testing::{Sample, first};
use crate::model::*;

fn count(n: usize) -> NonZeroUsize {
    NonZeroUsize::new(n).unwrap()
}

#[test]
fn keeping_fewer_arguments_fixed_is_the_use_bound_that_way_from_the_start() {
    let exact = Sample::usual();
    let kept = exact.bind().keeping_first(count(1)).unwrap();
    assert_eq!(kept, exact.with(|s| s.fixed = first(1)).bind());
    assert_eq!(kept.free_arguments(), ["hosts.conf"]);
}

#[test]
fn every_argument_may_stay_fixed_while_more_may_follow() {
    let exact = Sample::usual().bind();
    let kept = exact.keeping_first(count(2)).unwrap();
    assert!(kept.free_arguments().is_empty());
    assert_ne!(kept.key(), exact.key());
}

#[test]
fn no_more_arguments_are_kept_fixed_than_were_bound() {
    let exact = Sample::usual().bind();
    let one_fixed = exact.keeping_first(count(1)).unwrap();
    for (bound, asked, fixed) in [(&exact, 3, 2), (&one_fixed, 2, 1)] {
        assert_eq!(
            bound.keeping_first(count(asked)),
            Err(ShapeError::TooFewArguments { asked, fixed })
        );
    }
}

#[test]
fn what_was_found_for_other_arguments_is_no_use_of_the_request() {
    let usual = Sample::usual();
    let one_fixed = usual.with(|s| s.fixed = first(1));
    let other_text = usual.with(|s| s.arguments[0].0 = "--source");
    for (what, found) in [
        ("an argument less", one_fixed.found()),
        ("another text", other_text.found()),
    ] {
        assert_eq!(
            BoundUse::new(&usual.request(), Fixed::All, found),
            Err(ShapeError::OtherArguments),
            "{what}"
        );
    }
    assert_eq!(
        BoundUse::new(&usual.request(), first(3), usual.found()),
        Err(ShapeError::TooFewArguments { asked: 3, fixed: 2 })
    );
}
