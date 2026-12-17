use super::*;

/// What another user owns or can look into may be anybody's, whatever is said there.
#[test]
fn what_belongs_to_another_user_or_is_open_to_one_is_not_private() {
    let rows = [
        (501, 0o700, true),
        (501, 0o600, true),
        (502, 0o700, false),
        (501, 0o710, false),
        (501, 0o701, false),
    ];
    for (owner, mode, private) in rows {
        assert_eq!(is_private(501, owner, mode), private, "{owner} {mode:o}");
    }
}
