//! Starting an agent, holding it to its time, and ending it with everything it started.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use nix::sys::signal::Signal;

use yw_run::{AgentProgram, Answer, Exit, Order, RunKey};

use crate::environment::Environment;
use crate::processes::{Descendants, send};

/// How often a working agent is looked at.
const POLL: Duration = Duration::from_millis(50);

/// How often the processes it started are.
const LOOK: Duration = Duration::from_secs(2);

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
    /// It could not be started or followed; the sentence says why.
    NotRun(String),
}

/// Starts agents.
pub struct Agents<'a> {
    environment: Environment<'a>,
    grace: Duration,
}

impl<'a> Agents<'a> {
    /// How long an agent has to end by itself once it is asked to.
    pub const GRACE: Duration = Duration::from_secs(10);

    /// Starts agents with `environment`, giving one whose time is up `grace` to end by itself.
    pub fn new(environment: Environment<'a>, grace: Duration) -> Self {
        Self { environment, grace }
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
        let outcome = match self.follow(program, order, place, time) {
            Ok(Some(exit)) => Outcome::Answered(program.read(order, &exit)),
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
    fn follow(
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
        let mut child = Command::new(&invocation.program)
            .args(&invocation.arguments)
            .current_dir(place.tree)
            .env_clear()
            .envs(self.environment.of_agent(place.run, program))
            .stdin(File::open(&input)?)
            .stdout(File::create(&stdout)?)
            .stderr(Stdio::from(File::create(&stderr)?))
            .spawn()?;
        let Some(status) = self.wait(&mut child, time)? else {
            return Ok(None);
        };
        let read = |path| fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        Ok(Some(Exit {
            success: status.success(),
            stdout: read(&stdout)?,
            stderr: read(&stderr)?,
        }))
    }

    /// The status of `child` once it ends within `time`; none when it had to be ended.
    fn wait(&self, child: &mut Child, time: Duration) -> io::Result<Option<ExitStatus>> {
        let id = i32::try_from(child.id()).map_err(io::Error::other)?;
        let mut descendants = Descendants::default();
        let started = Instant::now();
        let mut looked = started;
        while started.elapsed() < time {
            if let Some(status) = child.try_wait()? {
                return Ok(Some(status));
            }
            if looked.elapsed() >= LOOK {
                descendants.look(id);
                looked = Instant::now();
            }
            std::thread::sleep(POLL);
        }
        descendants.look(id);
        send(id, Signal::SIGTERM);
        let asked = Instant::now();
        while child.try_wait()?.is_none() {
            if asked.elapsed() >= self.grace {
                descendants.look(id);
                child.kill()?;
                child.wait()?;
                break;
            }
            std::thread::sleep(POLL);
        }
        descendants.kill();
        Ok(None)
    }
}
