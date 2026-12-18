//! `yw run`: a work item handed to agents on this machine, from its tree and its claim to the pull
//! request a person decides on. The run's rules live in `yw-run`, the work on this machine in
//! `yw-run-local`; this command reads the item and the settings, tells the server what the run
//! holds and how it ended, and keeps the run's journal.

#[cfg(unix)]
mod journal;
#[cfg(unix)]
mod work;

use crate::cli::RunArgs;
use crate::context::Context;
use crate::failure::Failure;

/// Runs `yw run`.
///
/// # Errors
/// The [`Failure`] that stopped it.
#[cfg(unix)]
pub async fn run(args: RunArgs, ctx: &Context) -> Result<(), Failure> {
    use crate::cli::RunAction;
    match args.action {
        Some(RunAction::Status) => work::status(ctx).await,
        Some(RunAction::Resume { run }) => work::resume(&run, ctx).await,
        Some(RunAction::Stop { run }) => work::stop(&run, ctx).await,
        Some(RunAction::Log { run }) => work::log(&run, ctx),
        None => {
            let key = args.key.ok_or_else(|| {
                Failure::config(
                    "invalid_arguments",
                    "Name the work item to run: yw run <item>.",
                )
            })?;
            work::start(&key, args.areas, ctx).await
        }
    }
}

/// Runs `yw run`: on this system there is none.
///
/// # Errors
/// Always: runs end their agents by the signals of macOS and Linux.
#[cfg(not(unix))]
pub async fn run(_args: RunArgs, _ctx: &Context) -> Result<(), Failure> {
    Err(Failure::config(
        "unsupported",
        "yw run works on macOS and Linux.",
    ))
}
