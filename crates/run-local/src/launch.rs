//! Starting an agent and reading what it answered.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use yw_run::{AgentProgram, Answer, Argument, Exit, Order, RunKey};

use crate::environment::Environment;
use crate::supervise::{Ended, follow};

/// Where an agent works.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    /// The run it works for.
    pub run: &'a RunKey,
    /// The directory it is started in: the run's tree.
    pub tree: &'a Path,
    /// The directory its prompt and what it prints are kept in, outside the tree and private to the
    /// person: they hold whatever the agent read.
    pub records: &'a Path,
}

/// What became of an order.
#[derive(Debug)]
pub struct Launched {
    /// How long it took.
    pub took: Duration,
    /// How it ended.
    pub outcome: Outcome,
}

/// How an order ended.
#[derive(Debug)]
pub enum Outcome {
    /// The program ended by itself and answered.
    Answered(Answer),
    /// Its time was up; it was ended with everything it started. What it cost is not known, since a
    /// program tells that at its end.
    OutOfTime,
    /// A person stopped it; it was ended with everything it started.
    Stopped,
    /// It could not be started or followed; the sentence says why.
    NotRun(String),
}

/// Starts agents.
pub struct Agents<'a> {
    environment: Environment<'a>,
    grace: Duration,
    stop: Arc<AtomicBool>,
}

impl<'a> Agents<'a> {
    /// How long an agent has to end by itself once it is asked to.
    pub const GRACE: Duration = Duration::from_secs(10);

    /// Starts agents with `environment`, giving one whose time is up, or that `stop` stops,
    /// `grace` to end by itself.
    pub fn new(environment: Environment<'a>, grace: Duration, stop: Arc<AtomicBool>) -> Self {
        Self {
            environment,
            grace,
            stop,
        }
    }

    /// Has `program` carry out `order` at `place`, for `time` at most.
    pub fn launch(
        &self,
        program: &dyn AgentProgram,
        order: &Order<'_>,
        place: Place<'_>,
        time: Duration,
    ) -> Launched {
        let started = Instant::now();
        let outcome = match self.carry_out(program, order, place, time) {
            Ok(Some(exit)) => Outcome::Answered(program.read(order, &exit)),
            Ok(None) if self.stop.load(std::sync::atomic::Ordering::Relaxed) => Outcome::Stopped,
            Ok(None) => Outcome::OutOfTime,
            Err(error) => Outcome::NotRun(format!("{} could not be run: {error}", program.name())),
        };
        Launched {
            took: started.elapsed(),
            outcome,
        }
    }

    /// Runs the command of `order` to its end, or ends it after `time` and answers none.
    ///
    /// What it reads and prints goes through files rather than pipes: a process it leaves behind
    /// can hold a pipe open long after it ended.
    fn carry_out(
        &self,
        program: &dyn AgentProgram,
        order: &Order<'_>,
        place: Place<'_>,
        time: Duration,
    ) -> io::Result<Option<Exit>> {
        let invocation = program.invocation(order);
        let [input, stdout, stderr] =
            ["prompt", "stdout", "stderr"].map(|name| place.records.join(name));
        fs::write(&input, &invocation.input)?;
        let mut arguments = Vec::with_capacity(invocation.arguments.len());
        for argument in invocation.arguments {
            arguments.push(match argument {
                Argument::Text(text) => OsString::from(text),
                Argument::File { name, content } => {
                    let file = place.records.join("files").join(name);
                    if let Some(dir) = file.parent() {
                        fs::create_dir_all(dir)?;
                    }
                    fs::write(&file, content)?;
                    file.into_os_string()
                }
            });
        }
        let mut child = Command::new(&invocation.program)
            .args(&arguments)
            .current_dir(place.tree)
            .env_clear()
            .envs(self.environment.of_command(place.run, program.variables()))
            .stdin(File::open(&input)?)
            .stdout(File::create(&stdout)?)
            .stderr(File::create(&stderr)?)
            .spawn()?;
        let Ended::Exited(status) = follow(&mut child, time, self.grace, &self.stop)? else {
            return Ok(None);
        };
        let read = |path| fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        Ok(Some(Exit {
            success: status.success(),
            stdout: read(&stdout)?,
            stderr: read(&stderr)?,
        }))
    }
}
