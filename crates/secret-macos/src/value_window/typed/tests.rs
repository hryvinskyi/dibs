use yw_secret::model::SecretName;
use yw_secret::ports::SecretAsk;

use super::{explanation, typed};

#[test]
fn the_person_reads_whether_a_value_is_replaced_and_that_its_rules_end() {
    let name = SecretName::parse("deploy-token").unwrap();

    for replaces in [true, false] {
        let read = explanation(&SecretAsk {
            name: &name,
            replaces,
        });

        assert!(read.contains("every rule"), "{read}");
        assert_eq!(read.contains("replaces the value"), replaces, "{read}");
    }
}

#[test]
fn a_value_typed_twice_is_taken_as_it_was_typed() {
    let value = typed(" made up ", " made up ").unwrap();

    assert_eq!(value.expose(), " made up ");
}

#[test]
fn what_is_not_taken_is_explained_without_a_hint_of_it() {
    let mut explained = Vec::new();
    for (first, second) in [
        ("swordfish", "swordfisk"),
        ("", ""),
        ("swordfish\nswordfish", "swordfish\nswordfish"),
    ] {
        let why = typed(first, second).unwrap_err();

        assert!(!why.is_empty() && !why.contains("sword"), "{why}");
        explained.push(why);
    }
    explained.dedup();
    assert_eq!(explained.len(), 3, "each for its own reason: {explained:?}");
}
