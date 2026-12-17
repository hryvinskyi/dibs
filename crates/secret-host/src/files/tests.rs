use super::*;

#[test]
fn a_file_is_in_reach_of_who_may_write_to_it_and_of_its_owner_always() {
    let (user, other) = (501, 0);
    assert!(!is_in_reach(other, user, false));
    assert!(is_in_reach(other, user, true));
    assert!(is_in_reach(user, user, false), "they can take the right");
}
