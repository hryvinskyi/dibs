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
