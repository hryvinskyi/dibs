//! Running the project's checks on an agent's work.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use yw_run::{Check, Checks};

use crate::environment::Environment;
use crate::launch::Place;
use crate::settings::CheckCommand;
use crate::supervise::follow;

/// How much of the end of a check's output is kept: enough for an agent to see what failed.
const KEPT_LINES: usize = 60;
const KEPT_BYTES: usize = 8 * 1024;

/// What became of the checks.
#[derive(Debug)]
pub struct Checked {
    /// How long they took.
    pub took: Duration,
    /// How they ended.
    pub outcome: CheckedOutcome,
}

/// How running the checks ended.
#[derive(Debug)]
pub enum CheckedOutcome {
    /// Every check ran to its end.
    Ran(Checks),
    /// The time was up before they all had; the one at work was ended with everything it started.
    OutOfTime,
    /// One could not be run; the sentence says why.
    NotRun(String),
}

/// Runs checks, in the environment an agent gets, since they run the code it wrote.
pub struct Checker<'a> {
    environment: Environment<'a>,
    grace: Duration,
}

impl<'a> Checker<'a> {
    /// Runs checks with `environment`, giving one whose time is up `grace` to end by itself.
    pub fn new(environment: Environment<'a>, grace: Duration) -> Self {
        Self { environment, grace }
    }

    /// Runs every one of `commands` at `place`, the ones after a failed one too, so that an agent
    /// is told everything that is wrong at once; for `time` at most, all of them together.
    pub fn run(&self, commands: &[CheckCommand], place: Place<'_>, time: Duration) -> Checked {
        let started = Instant::now();
        let mut checks = Vec::new();
        let mut outcome = None;
        for command in commands {
            let left = time.saturating_sub(started.elapsed());
            match self.one(command, place, left) {
                Ok(Some(check)) => checks.push(check),
                Ok(None) => outcome = Some(CheckedOutcome::OutOfTime),
                Err(error) => {
                    outcome = Some(CheckedOutcome::NotRun(format!(
                        "The check '{}' could not be run: {error}",
                        command.name
                    )));
                }
            }
            if outcome.is_some() {
                break;
            }
        }
        Checked {
            took: started.elapsed(),
            outcome: outcome.unwrap_or_else(|| match Checks::new(checks) {
                Ok(checks) => CheckedOutcome::Ran(checks),
                Err(error) => CheckedOutcome::NotRun(error.to_string()),
            }),
        }
    }

    /// Runs one check; none when its time was up.
    fn one(
        &self,
        check: &CheckCommand,
        place: Place<'_>,
        time: Duration,
    ) -> io::Result<Option<Check>> {
        let log = place.records.join("check");
        let output = File::create(&log)?;
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(&check.command)
            .current_dir(place.tree)
            .env_clear()
            .envs(self.environment.of_command(place.run, &[]))
            .stdin(Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(output)
            .spawn()?;
        let Some(status) = follow(&mut child, time, self.grace)? else {
            return Ok(None);
        };
        Ok(Some(Check {
            name: check.name.clone(),
            passed: status.success(),
            output: end_of(&log)?,
        }))
    }
}

/// The last lines of what a check printed.
fn end_of(log: &Path) -> io::Result<String> {
    let bytes = fs::read(log)?;
    let tail = &bytes[bytes.len().saturating_sub(KEPT_BYTES)..];
    let text = String::from_utf8_lossy(tail);
    let lines: Vec<&str> = text.lines().collect();
    Ok(lines[lines.len().saturating_sub(KEPT_LINES)..].join("\n"))
}
