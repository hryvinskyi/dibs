//! A commit's name: what one value accepts, wherever a commit is named — a hold, a footprint's merge
//! base, a deployment, a pull request's head.

use crate::commit::CommitSha;

#[test]
fn a_commit_is_named_by_four_to_sixty_four_hexadecimal_digits_kept_in_lowercase() {
    let accepted = [
        ("abcd", "abcd"),
        (" ABC1234 ", "abc1234"),
        (&"f".repeat(64) as &str, &"f".repeat(64) as &str),
    ];
    for (named, kept) in accepted {
        assert_eq!(CommitSha::parse(named).unwrap().as_str(), kept, "{named:?}");
    }
    let sixty_five = "f".repeat(65);
    for refused in ["abc", "", "abcg", "ab cd", sixty_five.as_str()] {
        assert!(CommitSha::parse(refused).is_err(), "{refused:?}");
    }
}
