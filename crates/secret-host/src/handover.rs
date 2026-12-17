//! What a program is given beside its command line: its standard input, its descriptors and its
//! variables.

use std::ffi::OsString;
use std::io::{self, Write};
use std::os::fd::{AsFd, RawFd};
use std::process::{Command, Stdio};

use command_fds::{CommandFdExt, FdMapping};
use nix::fcntl::{FcntlArg, OFlag, fcntl};

use yw_secret::model::{Delivery, RunValue, RunValues};

use crate::descriptors;

/// The first descriptor after the standard ones.
const FIRST: RawFd = 3;

/// What is put together for one program. It holds the ends of pipes that nobody else may get, so it
/// goes away right after the start. It can hold a value among the variables, so it has no `Debug`.
#[derive(Default)]
pub(crate) struct Handover {
    input: Option<Stdio>,
    descriptors: Vec<FdMapping>,
    variables: Vec<(String, OsString)>,
}

impl Handover {
    /// Gives the program `end` as its next descriptor, and returns the path that names it there.
    pub(crate) fn descriptor(&mut self, end: io::PipeReader) -> String {
        format!("/dev/fd/{}", self.next(end))
    }

    /// Gives the program `end` as its standard input, which is empty otherwise.
    pub(crate) fn input(&mut self, end: io::PipeReader) {
        self.input = Some(end.into());
    }

    /// Gives the program a variable.
    pub(crate) fn variable(&mut self, name: impl Into<String>, value: impl Into<OsString>) {
        self.variables.push((name.into(), value.into()));
    }

    fn next(&mut self, end: io::PipeReader) -> RawFd {
        let child_fd = self
            .descriptors
            .last()
            .map_or(FIRST, |last| last.child_fd + 1);
        self.descriptors.push(FdMapping {
            parent_fd: end.into(),
            child_fd,
        });
        child_fd
    }

    /// Makes all of it, and nothing from this process's own environment, what `command` starts with.
    pub(crate) fn into_command(self, command: &mut Command) -> io::Result<()> {
        command
            .env_clear()
            .envs(self.variables)
            .stdin(self.input.unwrap_or_else(Stdio::null));
        if !self.descriptors.is_empty() {
            command
                .fd_mappings(self.descriptors)
                .map_err(io::Error::other)?;
        }
        Ok(())
    }
}

/// How a program is given its values.
pub(crate) trait ValueWay: Send + Sync {
    /// Hands one value over.
    fn give(&self, value: &RunValue, to: &mut Handover) -> io::Result<()>;
}

/// The value waits in a pipe that ends after it, and `YW_SECRET_FD_<NAME>` holds the number of its
/// descriptor.
struct ThroughDescriptor;

/// The value is what the variable of its own name holds. Every program of the user can read it there
/// while the program runs.
struct ThroughEnvironment;

impl ValueWay for ThroughDescriptor {
    fn give(&self, value: &RunValue, to: &mut Handover) -> io::Result<()> {
        let (reader, mut writer) = descriptors::pipe()?;
        // A value fits into an empty pipe. Where the system is short of room for pipes, this fails
        // instead of waiting for a reader that is not there yet.
        do_not_wait(&writer)?;
        writer.write_all(value.value.expose().as_bytes())?;
        drop(writer);
        let number = to.next(reader);
        to.variable(
            format!("YW_SECRET_FD_{}", value.variable),
            number.to_string(),
        );
        Ok(())
    }
}

impl ValueWay for ThroughEnvironment {
    fn give(&self, value: &RunValue, to: &mut Handover) -> io::Result<()> {
        to.variable(value.variable.to_string(), value.value.expose());
        Ok(())
    }
}

/// Hands `values` over in the way that was permitted.
pub(crate) fn give_values(
    values: &RunValues,
    delivery: Delivery,
    to: &mut Handover,
) -> io::Result<()> {
    let way: &dyn ValueWay = match delivery {
        Delivery::Descriptor => &ThroughDescriptor,
        Delivery::Environment => &ThroughEnvironment,
    };
    values.iter().try_for_each(|value| way.give(value, to))
}

/// Makes a read or a write at this end of a pipe answer at once. The other end is not changed.
pub(crate) fn do_not_wait(end: &impl AsFd) -> io::Result<()> {
    let flags = OFlag::from_bits_retain(fcntl(end, FcntlArg::F_GETFL)?);
    fcntl(end, FcntlArg::F_SETFL(flags | OFlag::O_NONBLOCK))?;
    Ok(())
}
