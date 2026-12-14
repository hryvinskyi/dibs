//! The tracker ingest on a schedule: every minute, one pass over each project that names a
//! tracker, bringing what changed there into yw. A project without a tracker is passed over.

use std::sync::Arc;
use std::time::Duration;

use yw_app::use_cases::UseCases;

use crate::stream::StopSignal;

/// How often the ingest reads the projects' trackers.
pub const READ_EVERY: Duration = Duration::from_secs(60);

/// Reads every project's tracker every `every` until `stop` is given. A pass that fails for one
/// project is logged and the others are read; a pass running when the stop comes is finished
/// first.
pub async fn run_tracker_ingest(app: Arc<UseCases>, every: Duration, mut stop: StopSignal) {
    tracing::info!(every_s = every.as_secs(), "the tracker ingest is scheduled");
    loop {
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            () = stop.stopped() => return,
        }
        match app.tracker_ingest.execute().await {
            Ok(report) => {
                for (project, error) in &report.failed {
                    tracing::error!(project = %project, code = error.code(), error = ?error, "what changed in a project's tracker could not be read");
                }
                if report.stopped > 0 {
                    tracing::info!(
                        projects = report.projects,
                        stopped = report.stopped,
                        "some tracker readings stopped early; yw tracker status says why"
                    );
                }
            }
            Err(error) => {
                tracing::error!(code = error.code(), error = ?error, "the tracker ingest could not list the projects");
            }
        }
    }
}
