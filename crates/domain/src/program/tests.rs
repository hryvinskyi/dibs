//! Which of a location's two names is in use, for every combination of what exists.

use super::*;

#[test]
fn the_new_name_is_used_when_it_exists_the_old_one_otherwise_and_the_new_one_is_created_last() {
    for (new_exists, old_exists, in_use) in [
        (true, true, InUse::New),
        (true, false, InUse::New),
        (false, true, InUse::Old),
        (false, false, InUse::NewToCreate),
    ] {
        assert_eq!(
            InUse::of(new_exists, old_exists),
            in_use,
            "new exists: {new_exists}, old exists: {old_exists}"
        );
    }
}

#[test]
fn the_location_in_use_is_the_old_one_only_when_the_old_one_alone_exists() {
    let pick = |in_use: InUse| in_use.pick("new", "old");
    assert_eq!(pick(InUse::New), "new");
    assert_eq!(pick(InUse::Old), "old");
    assert_eq!(
        pick(InUse::NewToCreate),
        "new",
        "only the new name is created"
    );
    let existing = |in_use: InUse| in_use.existing("new", "old");
    assert_eq!(existing(InUse::New), Some("new"));
    assert_eq!(existing(InUse::Old), Some("old"));
    assert_eq!(existing(InUse::NewToCreate), None, "nothing exists to use");
}

#[test]
fn the_program_answers_to_the_name_of_its_file_when_that_is_one_of_its_names_and_to_its_own_otherwise()
 {
    for (stem, name) in [
        ("yw", "yw"),
        ("dibs", "dibs"),
        ("DIBS", "dibs"),
        ("yw-dev", "yw"),
    ] {
        assert_eq!(started_as(stem), name, "{stem}");
    }
}

#[test]
fn each_name_has_the_other_as_its_twin_and_a_file_of_another_name_has_none() {
    assert_eq!(other_name("yw"), Some("dibs"));
    assert_eq!(other_name("dibs"), Some("yw"));
    assert_eq!(other_name("YW"), Some("dibs"), "a Windows file name");
    assert_eq!(other_name("yw-dev"), None);
}

#[test]
fn the_program_is_shown_by_its_name_and_a_member_who_holds_one_of_its_names_with_a_mark() {
    for (sender, shown) in [
        (Sender::Program, "yw"),
        (Sender::Member("alice"), "alice"),
        (Sender::Member("yw"), "yw (member)"),
        (Sender::Member("dibs"), "dibs (member)"),
    ] {
        assert_eq!(sender.to_string(), shown, "{sender:?}");
    }
}
