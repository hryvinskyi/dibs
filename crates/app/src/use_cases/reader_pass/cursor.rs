//! Where a reading step left off: the newest change it read, and the version tag of the answer
//! that held it, kept as one line of text under the step's name.

use time::{Duration, OffsetDateTime};

use yw_domain::ids::ProjectId;

use crate::error::AppError;
use crate::ports::{Etag, Store};
use crate::work::Work;

/// Where a listing left off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cursor {
    /// The newest change it read, or the time it read at when it read none.
    pub(crate) since: OffsetDateTime,
    /// The version tag of its answer.
    pub(crate) etag: Option<Etag>,
}

impl Cursor {
    /// The cursor kept as `text`: the time in nanoseconds since the epoch, then the tag after a
    /// space when there is one.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (since, etag) = match text.split_once(' ') {
            Some((since, etag)) => (since, Etag::parse(etag).ok()),
            None => (text, None),
        };
        let nanos: i128 = since.parse().ok()?;
        let since = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
        Some(Self { since, etag })
    }

    /// The cursor as it is kept.
    fn text(&self) -> String {
        let since = self.since.unix_timestamp_nanos();
        match &self.etag {
            Some(etag) => format!("{since} {}", etag.as_str()),
            None => since.to_string(),
        }
    }

    /// When the next listing starts reading, `overlap` before where this one left off.
    pub(crate) fn read_from(&self, overlap: Duration) -> OffsetDateTime {
        self.since - overlap
    }
}

/// Where the listing `source` of `project` left off; `None` before it first read.
pub(crate) async fn load(
    store: &dyn Store,
    project: ProjectId,
    source: &str,
) -> Result<Option<Cursor>, AppError> {
    let mut read = store.read().await?;
    Ok(read
        .tracker_cursor(project, source)
        .await?
        .as_deref()
        .and_then(Cursor::parse))
}

/// Keeps, in `work`, where the listing `source` left off.
pub(crate) async fn keep(
    work: &mut Work,
    source: &str,
    cursor: &Cursor,
    at: OffsetDateTime,
) -> Result<(), AppError> {
    let project = work.project_id();
    work.put_tracker_cursor(project, source, &cursor.text(), at)
        .await?;
    Ok(())
}

/// The newest of `times`, or `floor` when it is newer than all of them or there are none.
pub(crate) fn newest(
    times: impl Iterator<Item = OffsetDateTime>,
    floor: OffsetDateTime,
) -> OffsetDateTime {
    times.fold(floor, OffsetDateTime::max)
}
