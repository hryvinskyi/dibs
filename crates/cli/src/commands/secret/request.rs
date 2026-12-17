//! What is asked for, from the command line and the process it runs in.

use std::path::Path;

use yw_agent_host::HostRegistry;
use yw_secret::model::{AbsolutePath, Mappings, ProcessId, UseRequest, UseRequestParts, shown};

use crate::cli::SecretUseArgs;
use crate::failure::{Failure, sentence};
use crate::hosts;

/// The request for `args`, made in the current folder by `asker`. The folder and the bound files are
/// named by their real paths: rules are compared by them, so one named through a link would have the
/// person asked every time.
///
/// # Errors
/// A usage [`Failure`] when a path does not resolve or the request breaks a rule of its own.
pub(super) fn of(args: SecretUseArgs, asker: Option<ProcessId>) -> Result<UseRequest, Failure> {
    let wrong = |error: &dyn std::error::Error| {
        Failure::config("wrong_request", sentence(&error.to_string()))
    };
    let folder = real(Path::new("."))?;
    let bind = args.bind.iter().map(|file| real(file));
    let bind = bind.collect::<Result<_, _>>()?;
    let mut words = args.command.into_iter();
    UseRequest::new(UseRequestParts {
        program: words.next().unwrap_or_default(),
        arguments: words.collect(),
        folder,
        mappings: Mappings::new(args.mappings).map_err(|error| wrong(&error))?,
        bind,
        asker,
    })
    .map_err(|error| wrong(&error))
}

/// The real path of `path`, which may be relative to the current folder.
fn real(path: &Path) -> Result<AbsolutePath, Failure> {
    let unusable = |error: &dyn std::error::Error| {
        let path = shown(&path.display().to_string());
        Failure::config("wrong_path", format!("{path} cannot be used: {error}."))
    };
    let found = path.canonicalize().map_err(|error| unusable(&error))?;
    AbsolutePath::from_path(&found).map_err(|error| unusable(&error))
}

/// The agent host's process this one runs under, when the environment, read through `var`, names it.
/// The process that started this one is never taken for it: it is often a shell that ends with this
/// command, and a rule for the task would end with it.
pub(super) fn asker(
    registry: &HostRegistry,
    var: impl Fn(&str) -> Option<String>,
) -> Option<ProcessId> {
    let session = hosts::session_named(None, registry, &var)?;
    hosts::host_process(session.host, registry, &var, None).and_then(ProcessId::new)
}

#[cfg(test)]
mod tests;
