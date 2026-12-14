//! The tracker worker on a schedule: every 30 seconds, one pass over each project that names a
//! tracker, making the writes its outbox holds. A project without a tracker is passed over.

use std::sync::Arc;
use std::time::Duration;

use yw_app::use_cases::UseCases;

use crate::stream::StopSignal;

/// How often the worker passes over the projects.
pub const WRITE_EVERY: Duration = Duration::from_secs(30);

/// Passes over every project every `every` until `stop` is given. A pass that fails for one
/// project is logged and the others are passed over; a pass running when the stop comes is
/// finished first.
pub async fn run_tracker_worker(app: Arc<UseCases>, every: Duration, mut stop: StopSignal) {
    tracing::info!(every_s = every.as_secs(), "the tracker worker is scheduled");
    loop {
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            () = stop.stopped() => return,
        }
        match app.tracker_worker.execute().await {
            Ok(report) => {
                for (project, error) in &report.failed {
                    tracing::error!(project = %project, code = error.code(), error = ?error, "the tracker writes of a project could not be made");
                }
                if report.ran > 0 {
                    tracing::debug!(
                        projects = report.projects,
                        ran = report.ran,
                        "the tracker writes were made"
                    );
                }
            }
            Err(error) => {
                tracing::error!(code = error.code(), error = ?error, "the tracker worker could not list the projects");
            }
        }
    }
}
