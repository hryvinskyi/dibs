//! What yw makes of the pull requests it reads on the tracker: which end of one is still to be
//! recorded, how far back a listing by update reads, when whether one merges cleanly is news, and
//! which branch a merge names.

use time::{Duration, OffsetDateTime};

use super::values::TrackerRepo;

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
/// open) and the end yw last recorded of it: an end is recorded once, and a merge after a
/// recorded close (a pull request reopened and then merged) is recorded too.
pub fn end_to_report(end: Option<PullEnd>, reported: Option<PullEnd>) -> Option<PullEnd> {
    end.filter(|end| reported != Some(*end))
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
