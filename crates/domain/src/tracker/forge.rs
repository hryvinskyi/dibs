//! What yw makes of the pull requests it reads on the tracker: which end of one is still to be
//! recorded, how far back a listing by update reads, when whether one merges cleanly is news, and
//! which branch a merge names; which commit status it writes on a pull request's head and which
//! one it takes back, and how many one pass writes; and which workflow run ends a hold that waits
//! for one.

use time::{Duration, OffsetDateTime};

use super::pacing::writes_left;
use super::values::TrackerRepo;
use crate::commit::CommitSha;
use crate::pr_status::{PrState, StatusContext};
use crate::slot::{EndWord, WorkflowName};

/// How far before the newest update the last listing saw the next listing reads again, so that a
/// pull request updated while a listing was paged is not missed.
pub const LISTING_OVERLAP: Duration = Duration::minutes(10);

/// How a pull request ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PullEnd {
    /// Merged into its base.
    Merged,
    /// Closed without being merged.
    Closed,
}

impl PullEnd {
    /// Every end.
    pub const ALL: [Self; 2] = [Self::Merged, Self::Closed];

    /// The name the end is stored under.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Merged => "merged",
            Self::Closed => "closed",
        }
    }

    /// The end stored under `key`.
    pub fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|end| end.key() == key)
    }
}

/// The end of a pull request yw has yet to record, given how it now stands (`None` while it is
/// open), the end yw last recorded of it, and whether a claim in review still waits for it
/// (`waited_for`): an end is recorded once, and a merge after a recorded close (a pull request
/// reopened and then merged) is recorded too. An end recorded already is recorded again for a claim
/// that recorded the pull request since: the record settles every claim that waits, so none does
/// after it.
pub fn end_to_report(
    end: Option<PullEnd>,
    reported: Option<PullEnd>,
    waited_for: bool,
) -> Option<PullEnd> {
    end.filter(|end| waited_for || reported != Some(*end))
}

/// The end yw keeps as recorded of a pull request read as standing at `end`: a pull request read
/// open again forgets it, so that its next end is recorded as well.
pub fn kept_report(end: Option<PullEnd>, reported: Option<PullEnd>) -> Option<PullEnd> {
    end.and(reported)
}

/// The oldest update a listing reads back to, given the newest update the last listing saw.
pub fn listing_floor(cursor: OffsetDateTime) -> OffsetDateTime {
    cursor - LISTING_OVERLAP
}

/// Whether a pull request last updated at `updated` falls inside the listing that reads back
/// from `cursor`.
pub fn in_listing_window(cursor: OffsetDateTime, updated: OffsetDateTime) -> bool {
    updated >= listing_floor(cursor)
}

/// Whether a pull request merges cleanly, to tell yw, given what GitHub answered (`None` while it
/// is still working it out) and what yw was last told: only a known answer that differs.
pub fn mergeability_to_tell(read: Option<bool>, told: Option<bool>) -> Option<bool> {
    read.filter(|mergeable| told != Some(*mergeable))
}

/// The branch a merge of a pull request of `repo` names: its head branch `head_ref` when that
/// branch lives in `repo` itself (`head_repo`), and none for a branch of a fork, whose name means
/// nothing in `repo`, or of a fork that is gone.
pub fn merged_head<'a>(
    repo: &TrackerRepo,
    head_repo: Option<&TrackerRepo>,
    head_ref: &'a str,
) -> Option<&'a str> {
    (head_repo == Some(repo)).then_some(head_ref)
}

/// The most commit statuses one pass writes, over every repository of its project.
pub const MOST_STATUSES_A_PASS: usize = 20;

/// A commit status as the tracker files it on a commit: one per context, the last written
/// standing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitStatus {
    /// Whether it lets the pull request be merged.
    pub state: PrState,
    /// What it says, as everyone who reads the repository sees it.
    pub description: String,
    /// The name it is filed under.
    pub context: StatusContext,
}

/// Whether `wanted` is written over `last`, the status last written on the same commit under the
/// same context: only when none was, or its state or description changed. The tracker keeps a
/// bounded number of statuses per commit and counts every write against its limit on content
/// created, so the same status is never written twice.
pub fn status_to_write(last: Option<&CommitStatus>, wanted: &CommitStatus) -> bool {
    last.is_none_or(|last| last != wanted)
}

/// The status that takes back `last`, one yw wrote and no longer stands behind — the repository
/// stopped wanting one, its context changed, or the author is no longer a member: one success
/// under its context saying it is no longer checked, so nothing yw wrote holds a pull request
/// back. A success holds nothing back, and is only forgotten.
pub fn withdrawal_of(last: &CommitStatus) -> Option<CommitStatus> {
    (last.state != PrState::Success).then(|| CommitStatus {
        state: PrState::Success,
        description: format!("no longer checked by {}", last.context),
        context: last.context.clone(),
    })
}

/// Whether a pass that wrote `this_pass` statuses writes one more, under a token that made
/// `in_the_hour` writes in the last hour, whatever made them: at most
/// [`MOST_STATUSES_A_PASS`] a pass, and none once the token's hour is full.
pub fn status_room(this_pass: usize, in_the_hour: u64) -> bool {
    this_pass < MOST_STATUSES_A_PASS && writes_left(in_the_hour) > 0
}

/// One run of a workflow, as the tracker lists the runs of a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowRun {
    /// The tracker's id of it; a later run of two made at once has the higher one.
    pub id: u64,
    /// The workflow's file (`.github/workflows/deploy.yml`), which the tracker may suffix with the
    /// ref it was read at (`…@refs/heads/main`); `None` when it names none.
    pub path: Option<String>,
    /// The workflow's display name; `None` when it names none.
    pub name: Option<String>,
    /// Whether it completed.
    pub completed: bool,
    /// How it ended (`success`, `failure`, `cancelled`, …), once it completed.
    pub conclusion: Option<EndWord>,
    /// When it was made.
    pub created_at: OffsetDateTime,
    /// The commit it ran for.
    pub head_sha: CommitSha,
}

impl WorkflowRun {
    /// Its workflow's file, without the ref the tracker may suffix it with.
    fn file(&self) -> Option<&str> {
        self.path
            .as_deref()
            .map(|path| path.split_once('@').map_or(path, |(file, _)| file))
    }

    /// Whether it is a run of the workflow whose file `workflow` names: by the file's name
    /// (`deploy.yml`) or its whole path, exactly.
    fn of_file(&self, workflow: &str) -> bool {
        self.file().is_some_and(|file| {
            file == workflow
                || file
                    .rsplit_once('/')
                    .is_some_and(|(_, name)| name == workflow)
        })
    }
}

/// How the run a hold waits for ended, or `None` while it has not: the latest run of the hold's
/// workflow for `commit`, once it completed. A hold names its workflow as a person writes it, so
/// its file is matched first, and its display name only when no file matches and exactly one
/// workflow carries that name: two workflows may share one, and a guess would end a hold on the
/// wrong run. A run of another workflow or another commit ends nothing, and an older run that
/// finished does not end a hold whose latest run still runs.
pub fn finished_run_of(
    runs: &[WorkflowRun],
    workflow: &WorkflowName,
    commit: &CommitSha,
) -> Option<EndWord> {
    let wanted = workflow.as_str();
    let of_commit: Vec<&WorkflowRun> = runs.iter().filter(|run| run.head_sha == *commit).collect();
    let mut own: Vec<&WorkflowRun> = of_commit
        .iter()
        .copied()
        .filter(|run| run.of_file(wanted))
        .collect();
    if own.is_empty() {
        let named: Vec<&WorkflowRun> = of_commit
            .iter()
            .copied()
            .filter(|run| run.name.as_deref() == Some(wanted))
            .collect();
        let mut carriers: Vec<Option<&str>> = named.iter().map(|run| run.file()).collect();
        carriers.sort_unstable();
        carriers.dedup();
        if carriers.len() == 1 {
            own = named;
        }
    }
    let latest = own.into_iter().max_by_key(|run| (run.created_at, run.id))?;
    if latest.completed {
        latest.conclusion.clone()
    } else {
        None
    }
}
