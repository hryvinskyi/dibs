//! What the forge decides of the pull requests it reads: which end is still to be recorded, how
//! far back a listing reads, when whether one merges cleanly is news, and which branch a merge
//! names.

use time::Duration;

use crate::testing::at;
use crate::tracker::{
    PullEnd, TrackerRepo, end_to_report, in_listing_window, kept_report, mergeability_to_tell,
    merged_head,
};

#[test]
fn an_end_is_recorded_once_and_a_reopened_pull_requests_next_end_again() {
    let rows = [
        (None, None, None),
        (Some(PullEnd::Merged), None, Some(PullEnd::Merged)),
        (Some(PullEnd::Merged), Some(PullEnd::Merged), None),
        (Some(PullEnd::Closed), None, Some(PullEnd::Closed)),
        (Some(PullEnd::Closed), Some(PullEnd::Closed), None),
        (
            Some(PullEnd::Merged),
            Some(PullEnd::Closed),
            Some(PullEnd::Merged),
        ),
    ];
    for (end, reported, expected) in rows {
        assert_eq!(
            end_to_report(end, reported),
            expected,
            "{end:?} after {reported:?}"
        );
    }
    assert_eq!(
        kept_report(None, Some(PullEnd::Closed)),
        None,
        "a pull request read open again forgets the end recorded of it"
    );
    assert_eq!(
        kept_report(Some(PullEnd::Closed), Some(PullEnd::Closed)),
        Some(PullEnd::Closed)
    );
}

#[test]
fn a_listing_reads_back_ten_minutes_past_where_the_last_one_left_off() {
    let cursor = at(60);
    for (updated, inside) in [(at(50), true), (at(50) - Duration::seconds(1), false)] {
        assert_eq!(in_listing_window(cursor, updated), inside, "{updated}");
    }
}

#[test]
fn whether_a_pull_request_merges_cleanly_is_told_only_when_known_and_changed() {
    let rows = [
        (None, Some(false), None),
        (Some(true), Some(true), None),
        (Some(false), None, Some(false)),
        (Some(true), Some(false), Some(true)),
    ];
    for (read, told, expected) in rows {
        assert_eq!(
            mergeability_to_tell(read, told),
            expected,
            "read {read:?} after {told:?}"
        );
    }
}

#[test]
fn a_merge_names_its_branch_only_when_the_branch_lives_in_the_pull_requests_own_repository() {
    let repo = TrackerRepo::parse("acme/widgets").unwrap();
    let fork = TrackerRepo::parse("dave/widgets").unwrap();
    assert_eq!(
        merged_head(&repo, Some(&repo), "bob/42-refunds"),
        Some("bob/42-refunds")
    );
    assert_eq!(merged_head(&repo, Some(&fork), "bob/42-refunds"), None);
    assert_eq!(merged_head(&repo, None, "bob/42-refunds"), None);
}
