//! The readings of the trackers on a schedule: the ingest every minute brings what changed on
//! the tracker into yw, and the forge every two minutes brings in the pull requests of the
//! tracker's repositories. Each run passes once over each project that names a tracker; a project
//! without one is passed over.

use std::future::Future;
use std::time::Duration;

use yw_app::error::AppError;
use yw_app::use_cases::PassesReport;

use crate::stream::StopSignal;

/// How often the ingest reads the projects' trackers.
pub const INGEST_EVERY: Duration = Duration::from_secs(60);

/// How often the forge reads the pull requests of the projects' repositories.
pub const FORGE_EVERY: Duration = Duration::from_secs(120);

/// Runs `read`, the reading named `reading`, every `every` until `stop` is given. A run that
/// fails for one project is logged and the others are read; a run going when the stop comes is
/// finished first.
pub async fn run_tracker_reading<F, R>(
    reading: &'static str,
    every: Duration,
    mut stop: StopSignal,
    read: F,
) where
    F: Fn() -> R + Send,
    R: Future<Output = Result<PassesReport, AppError>> + Send,
{
    tracing::info!(
        reading,
        every_s = every.as_secs(),
        "a tracker reading is scheduled"
    );
    loop {
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            () = stop.stopped() => return,
        }
        match read().await {
            Ok(report) => {
                for (project, error) in &report.failed {
                    tracing::error!(reading, project = %project, code = error.code(), error = ?error, "a project's tracker could not be read");
                }
                if report.stopped > 0 {
                    tracing::info!(
                        reading,
                        projects = report.projects,
                        stopped = report.stopped,
                        "some tracker readings stopped early; yw tracker status says why"
                    );
                }
            }
            Err(error) => {
                tracing::error!(reading, code = error.code(), error = ?error, "a tracker reading could not list the projects");
            }
        }
    }
}
