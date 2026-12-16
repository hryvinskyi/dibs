//! What the forge decides of the pull requests it reads: which end is still to be recorded, how
//! far back a listing reads, when whether one merges cleanly is news, and which branch a merge
//! names; which commit status is written and which one taken back, how many a pass writes; and
//! which workflow run ends the hold that waits for it.

use time::Duration;

use crate::commit::CommitSha;
use crate::pr_status::{PrState, StatusContext};
use crate::slot::{EndWord, WorkflowName};
use crate::testing::at;
use crate::tracker::{
    CommitStatus, MOST_STATUSES_A_PASS, PullEnd, TrackerRepo, WorkflowRun, end_to_report,
    finished_run_of, in_listing_window, kept_report, mergeability_to_tell, merged_head,
    status_room, status_to_write, withdrawal_of,
};

#[test]
fn an_end_is_recorded_once_and_again_for_a_claim_that_waits_or_a_reopened_pull_request() {
    let merged = Some(PullEnd::Merged);
    let closed = Some(PullEnd::Closed);
    let rows = [
        (None, None, false, None),
        (merged, None, false, merged),
        (merged, merged, false, None),
        (closed, None, false, closed),
        (closed, closed, false, None),
        (merged, closed, false, merged),
        (merged, merged, true, merged),
    ];
    for (end, reported, waited_for, expected) in rows {
        assert_eq!(
            end_to_report(end, reported, waited_for),
            expected,
            "{end:?} after {reported:?}, waited for: {waited_for}"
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

fn status(state: PrState, description: &str) -> CommitStatus {
    CommitStatus {
        state,
        description: description.to_owned(),
        context: StatusContext::parse("dibs").unwrap(),
    }
}

#[test]
fn a_status_is_written_only_when_none_was_or_its_state_or_description_changed() {
    let wanted = status(
        PrState::Failure,
        "A freezing action is in progress until 10:00 UTC.",
    );
    let rows = [
        (None, true),
        (Some(wanted.clone()), false),
        (
            Some(status(
                PrState::Failure,
                "A freezing action is in progress until 11:00 UTC.",
            )),
            true,
        ),
        (
            Some(status(
                PrState::Success,
                "A freezing action is in progress until 10:00 UTC.",
            )),
            true,
        ),
    ];
    for (last, write) in rows {
        assert_eq!(
            status_to_write(last.as_ref(), &wanted),
            write,
            "after {last:?}"
        );
    }
}

#[test]
fn a_status_taken_back_is_one_success_under_its_context_and_a_success_is_only_forgotten() {
    let failed = status(
        PrState::Failure,
        "A freezing action is in progress until 10:00 UTC.",
    );
    assert_eq!(
        withdrawal_of(&failed),
        Some(status(PrState::Success, "no longer checked by dibs"))
    );
    assert_eq!(
        withdrawal_of(&status(PrState::Success, "Nothing freezes it.")),
        None
    );
}

#[test]
fn a_pass_writes_twenty_statuses_at_most_and_none_once_the_tokens_hour_holds_four_hundred_writes() {
    let rows = [
        (MOST_STATUSES_A_PASS - 1, 399, true),
        (MOST_STATUSES_A_PASS, 0, false),
        (0, 400, false),
    ];
    for (this_pass, in_the_hour, room) in rows {
        assert_eq!(
            status_room(this_pass, in_the_hour),
            room,
            "{this_pass} this pass, {in_the_hour} in the hour"
        );
    }
}

const FULL: &str = "abc1234000000000000000000000000000000000";

fn run(id: u64, path: Option<&str>, name: &str, minute: i64, done: Option<&str>) -> WorkflowRun {
    WorkflowRun {
        id,
        path: path.map(str::to_owned),
        name: Some(name.to_owned()),
        completed: done.is_some(),
        conclusion: done.map(|word| EndWord::parse(word).unwrap()),
        created_at: at(minute),
        head_sha: CommitSha::parse(FULL).unwrap(),
    }
}

fn finished(runs: &[WorkflowRun], workflow: &str) -> Option<String> {
    finished_run_of(
        runs,
        &WorkflowName::parse(workflow).unwrap(),
        &CommitSha::parse(FULL).unwrap(),
    )
    .map(|word| word.as_str().to_owned())
}

#[test]
fn the_latest_run_of_the_holds_workflow_ends_the_hold_once_it_completed() {
    let deploy = Some(".github/workflows/deploy.yml");
    let other = Some(".github/workflows/test.yml");
    let rows: [(&str, Vec<WorkflowRun>, Option<&str>); 7] = [
        (
            "by its file name",
            vec![run(1, deploy, "Deploy", 0, Some("success"))],
            Some("success"),
        ),
        (
            "by a path carrying the ref it was read at",
            vec![run(
                1,
                Some(".github/workflows/deploy.yml@refs/heads/main"),
                "Deploy",
                0,
                Some("failure"),
            )],
            Some("failure"),
        ),
        (
            "an older run that finished while the latest still runs",
            vec![
                run(1, deploy, "Deploy", 0, Some("success")),
                run(2, deploy, "Deploy", 5, None),
            ],
            None,
        ),
        (
            "the latest of two finished",
            vec![
                run(1, deploy, "Deploy", 0, Some("success")),
                run(2, deploy, "Deploy", 5, Some("cancelled")),
            ],
            Some("cancelled"),
        ),
        (
            "another workflow's run of the same commit",
            vec![run(1, other, "Deploy staging", 0, Some("success"))],
            None,
        ),
        (
            "a run of another commit",
            vec![WorkflowRun {
                head_sha: CommitSha::parse("def5678").unwrap(),
                ..run(1, deploy, "Deploy", 0, Some("success"))
            }],
            None,
        ),
        (
            "two runs created at once, the higher id the later",
            vec![
                run(9, deploy, "Deploy", 0, None),
                run(3, deploy, "Deploy", 0, Some("success")),
            ],
            None,
        ),
    ];
    for (case, runs, ended) in rows {
        assert_eq!(finished(&runs, "deploy.yml").as_deref(), ended, "{case}");
    }
}

#[test]
fn a_hold_names_its_workflow_by_display_name_only_when_no_file_matches_and_one_workflow_has_it() {
    let one = [run(
        1,
        Some(".github/workflows/ship.yml"),
        "Deploy",
        0,
        Some("success"),
    )];
    assert_eq!(finished(&one, "Deploy").as_deref(), Some("success"));
    let shared = [
        run(
            1,
            Some(".github/workflows/ship.yml"),
            "Deploy",
            0,
            Some("success"),
        ),
        run(
            2,
            Some(".github/workflows/ship-eu.yml"),
            "Deploy",
            1,
            Some("success"),
        ),
    ];
    assert_eq!(
        finished(&shared, "Deploy"),
        None,
        "two workflows share the name"
    );
    let by_file = [
        run(
            1,
            Some(".github/workflows/Deploy"),
            "Ship",
            0,
            Some("failure"),
        ),
        run(
            2,
            Some(".github/workflows/ship.yml"),
            "Deploy",
            1,
            Some("success"),
        ),
    ];
    assert_eq!(
        finished(&by_file, "Deploy").as_deref(),
        Some("failure"),
        "a file of that name wins over a display name"
    );
}
