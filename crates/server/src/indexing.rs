//! The search indexer as a background task: a pass every [`INDEX_EVERY`], and one shortly after
//! members write, once the burst of writes has gone quiet for [`QUIET_FOR`], so what they change
//! is searchable within seconds without a pass per write.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::broadcast;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

use yw_search::Indexer;

use crate::adapters::Wakeup;
use crate::stream::StopSignal;

/// How often the indexer runs when nothing wakes it.
pub const INDEX_EVERY: Duration = Duration::from_secs(10);

/// How long the writes that woke the indexer must have stopped before it runs.
pub const QUIET_FOR: Duration = Duration::from_millis(250);

/// What woke the indexer.
enum Woken {
    /// Its schedule, or a write.
    Run,
    /// The stop.
    Stop,
}

/// Indexes every `every`, and after each burst of writes `wakeups` announces, until `stop` is
/// given. A pass already running when the stop comes is finished first. Each pass that indexed
/// something logs the model and how many items it indexed and embedded; a project that fails is
/// logged and the others are indexed.
pub async fn run_indexer(
    indexer: Arc<Indexer>,
    every: Duration,
    mut wakeups: broadcast::Receiver<Wakeup>,
    mut stop: StopSignal,
) {
    match indexer.model() {
        Some(model) => {
            tracing::info!(every_s = every.as_secs(), model = %model, "the search indexer is scheduled");
        }
        None => {
            tracing::info!(
                every_s = every.as_secs(),
                "the search indexer is scheduled; matching by meaning is off, items are matched by their words"
            );
        }
    }
    let mut listening = true;
    loop {
        let woken = tokio::select! {
            () = tokio::time::sleep(every) => Woken::Run,
            woke = wakeups.recv(), if listening => {
                if matches!(woke, Err(RecvError::Closed)) {
                    listening = false;
                }
                quiet(&mut wakeups, &mut stop).await
            }
            () = stop.stopped() => Woken::Stop,
        };
        if matches!(woken, Woken::Stop) {
            return;
        }
        index(&indexer).await;
    }
}

/// Waits until no wake-up came for [`QUIET_FOR`], or the stop.
async fn quiet(wakeups: &mut broadcast::Receiver<Wakeup>, stop: &mut StopSignal) -> Woken {
    loop {
        tokio::select! {
            () = tokio::time::sleep(QUIET_FOR) => {}
            () = stop.stopped() => return Woken::Stop,
        }
        let mut more = false;
        while let Ok(_) | Err(TryRecvError::Lagged(_)) = wakeups.try_recv() {
            more = true;
        }
        if !more {
            return Woken::Run;
        }
    }
}

async fn index(indexer: &Indexer) {
    match indexer.execute().await {
        Ok(report) => {
            for (project, error) in &report.failed {
                tracing::error!(project = %project, code = error.code(), error = ?error, "the search index of a project could not be brought up to date");
            }
            if report.indexed + report.embedded > 0 {
                let model = indexer.model();
                tracing::info!(
                    model = model.as_ref().map(ToString::to_string),
                    indexed = report.indexed,
                    embedded = report.embedded,
                    "the search index was brought up to date"
                );
            }
        }
        Err(error) => {
            tracing::error!(code = error.code(), error = ?error, "the search indexer could not list the projects");
        }
    }
}
