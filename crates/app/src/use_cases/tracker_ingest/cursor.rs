//! How far back the ingest's listings read, and when the ingest first read a project; where each
//! listing left off is kept as every reading pass keeps it.

use time::{Duration, OffsetDateTime};

pub(super) use crate::use_cases::reader_pass::cursor::{Cursor, keep, load, newest};

use crate::error::AppError;
use crate::ports::Store;
use crate::use_cases::reader_pass::PassRun;
use crate::work::Work;

/// How far before where a listing left off the next one starts reading, so that a change made
/// while the last one read is not missed.
pub(super) const OVERLAP: Duration = Duration::minutes(5);

/// The name the time of the project's first pass is kept under.
const FIRST_PASS: &str = "ingest first pass";

/// When the ingest first read the project: the start of the run reading it now, the first time.
pub(super) async fn first_pass(
    store: &dyn Store,
    run: &PassRun<'_>,
) -> Result<OffsetDateTime, AppError> {
    if let Some(first) = load(store, run.project, FIRST_PASS).await? {
        return Ok(first.since);
    }
    let mut work = Work::begin_unattended(store, run.project).await?;
    let first = Cursor {
        since: run.started,
        etag: None,
    };
    keep(&mut work, FIRST_PASS, &first, run.started).await?;
    work.commit_quietly().await?;
    Ok(run.started)
}
