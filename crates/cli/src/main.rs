//! The `yw` command-line binary and its composition root: it reads the environment once, takes
//! each older `DIBS_<X>` for an unset `YW_<X>`, builds the client from it, runs one command, and
//! exits `0` when it succeeded, `1` when the service refused, `2` for a usage or configuration
//! error, `3` when the server could not be reached.
//!
//! `yw hook` is the exception: it answers an agent host, and its status is the host adapter's,
//! never `2`, whatever went wrong — a command line clap refuses included.

mod cli;
mod commands;
mod context;
mod failure;
mod git;
mod guard;
mod hosts;
mod mcp;
mod output;
mod release;

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::IsTerminal;
use std::process::ExitCode;
use std::time::Instant;

use clap::Parser;
use clap::error::ErrorKind;
use yw_client::checkout::Checkout;
use yw_domain::config_names::{self, ConfigNames};

use crate::cli::{Cli, Command, Invocation};
use crate::context::Context;
use crate::failure::Failure;
use crate::output::Printer;

/// The variable that turns on diagnostic logging to standard error (`debug`, `info`, …).
const LOG_VAR: &str = "YW_LOG";

fn main() -> ExitCode {
    let started = Instant::now();
    remove_replaced_binary();
    let args: Vec<OsString> = std::env::args_os().collect();
    let names = config_names::resolve(
        std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect(),
    );
    let mut old_names = OldNames::of(&names);
    let env = names.variables;
    if let Some(level) = env
        .get(LOG_VAR)
        .and_then(|level| level.parse::<tracing::Level>().ok())
    {
        tracing_subscriber::fmt()
            .with_writer(std::io::stderr)
            .with_max_level(level)
            .init();
    }
    let cli = match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(error) => {
            let shown = matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            );
            if let Some((host, event)) = commands::hook::hook_words(&args).filter(|_| !shown) {
                old_names.to_log();
                return commands::hook::hook(&host, &event, &env, started);
            }
            error.exit()
        }
    };
    let printer = Printer::new(cli.json, std::io::stdout().is_terminal());
    let command = match cli.command {
        Invocation::Hook(hook) => {
            old_names.to_log();
            return commands::hook::hook(&hook.host, &hook.event, &env, started);
        }
        Invocation::Doctor => {
            old_names.add_ignored_file();
            old_names.to_person(printer);
            return match commands::doctor::doctor(&env, printer) {
                Ok(()) => ExitCode::SUCCESS,
                Err(failure) => {
                    printer.failure(&failure);
                    failure.exit_code()
                }
            };
        }
        Invocation::Service(command) => command,
    };
    old_names.add_ignored_file();
    if command.speaks_to_an_agent_host() {
        old_names.to_log();
    } else {
        old_names.to_person(printer);
    }
    match run(command, env, printer) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            printer.failure(&failure);
            failure.exit_code()
        }
    }
}

/// What the older names came to: each variable read in place of an unset new one, each ignored
/// because its new one is set to another value, and a checkout's configuration file under its
/// older name ignored beside the new one. It is said once per run.
struct OldNames {
    notices: Vec<String>,
}

impl OldNames {
    fn of(names: &ConfigNames) -> Self {
        let notices = names
            .read_in_place
            .iter()
            .map(ToString::to_string)
            .chain(names.ignored.iter().map(ToString::to_string))
            .collect();
        Self { notices }
    }

    /// Adds the sentence saying that the checkout of the current directory ignores its
    /// configuration file under the older name, when it does. A hook never adds it: there the
    /// session's brief says it.
    fn add_ignored_file(&mut self) {
        let ignored = std::env::current_dir()
            .ok()
            .and_then(|cwd| Checkout::discover(&cwd).ok().flatten())
            .and_then(|checkout| checkout.ignored_file());
        self.notices.extend(ignored);
    }

    /// Says it on standard error, to the person who runs the command.
    fn to_person(&self, printer: Printer) {
        for notice in &self.notices {
            printer.warn(notice);
        }
    }

    /// Says it in the log, where an agent host reads the command's standard streams.
    fn to_log(&self) {
        for notice in &self.notices {
            tracing::warn!("{notice}");
        }
    }
}

/// Deletes the binary a self-update renamed aside on Windows, which cannot delete a running
/// executable; on the next start it no longer runs.
#[cfg(windows)]
fn remove_replaced_binary() {
    if let Ok(binary) = std::env::current_exe() {
        yw_client::update::install::remove_previous(&binary);
    }
}

/// Nothing is left aside where a running binary can be replaced in place.
#[cfg(not(windows))]
fn remove_replaced_binary() {}

fn run(command: Command, env: HashMap<String, String>, printer: Printer) -> Result<(), Failure> {
    let cwd = std::env::current_dir()
        .map_err(|_| Failure::config("no_directory", "The current directory cannot be read."))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::config("no_runtime", "The command could not start its runtime."))?;
    let off = guard::switched_off(env.get(guard::OFF_VAR).map(String::as_str));
    let reports_after = command.reports_after(off);
    let options = command.client_options();
    let ctx = Context::new(env, cwd, printer, options);
    let result = runtime.block_on(commands::run(command, &ctx));
    if reports_after {
        commands::sync::report_later(&ctx);
    }
    result
}
