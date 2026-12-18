//! The forge as GitHub's own program `gh` reaches it, signed in as the person.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Deserialize;

use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_run::{Forge, ForgeError, NewPullRequest, PrState};

use crate::supervise::{Ended, NEVER, follow};

/// How long `gh` has for one answer.
const TIME: Duration = Duration::from_secs(120);

/// GitHub through `gh`, for the repository of one checkout.
pub struct GhForge {
    program: PathBuf,
    checkout: PathBuf,
}

#[derive(Deserialize)]
struct Listed {
    url: String,
}

#[derive(Deserialize)]
struct Viewed {
    state: String,
}

impl GhForge {
    /// `program` run in `checkout`, whose remote names the repository.
    pub fn new(program: &Path, checkout: &Path) -> Self {
        Self {
            program: program.to_path_buf(),
            checkout: checkout.to_path_buf(),
        }
    }

    fn name(&self) -> String {
        self.program.display().to_string()
    }

    /// What `gh` printed for `arguments`. Its answers here are a line or two, so they wait in
    /// the pipes until it ends.
    fn answer(&self, arguments: &[&str]) -> Result<String, ForgeError> {
        let not_run = |source| ForgeError::NotRun {
            program: self.name(),
            source,
        };
        let mut child = Command::new(&self.program)
            .args(arguments)
            .current_dir(&self.checkout)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(not_run)?;
        let Ended::Exited(status) =
            follow(&mut child, TIME, Duration::from_secs(5), &NEVER).map_err(not_run)?
        else {
            return Err(ForgeError::OutOfTime(self.name()));
        };
        let read = |stream: Option<&mut dyn Read>| {
            let mut text = String::new();
            if let Some(stream) = stream {
                let _ = stream.read_to_string(&mut text);
            }
            text
        };
        let stdout = read(child.stdout.as_mut().map(|s| s as &mut dyn Read));
        if status.success() {
            return Ok(stdout);
        }
        let stderr = read(child.stderr.as_mut().map(|s| s as &mut dyn Read));
        Err(ForgeError::Refused {
            program: self.name(),
            said: stderr.trim().to_owned(),
        })
    }

    fn unreadable(&self, answer: &str) -> ForgeError {
        ForgeError::Unreadable {
            program: self.name(),
            answer: answer.trim().to_owned(),
        }
    }

    /// The pull request a web address of one names: `<owner>/<name>/pull/<number>` at its end.
    fn named_by(&self, url: &str) -> Result<PrRef, ForgeError> {
        let parts: Vec<&str> = url
            .trim()
            .trim_end_matches('/')
            .rsplit('/')
            .take(4)
            .collect();
        match parts.as_slice() {
            [number, "pull", name, owner] => {
                PrRef::parse(&format!("{owner}/{name}#{number}")).map_err(|_| self.unreadable(url))
            }
            _ => Err(self.unreadable(url)),
        }
    }
}

impl Forge for GhForge {
    fn open_pull_request(&self, branch: &BranchName) -> Result<Option<PrRef>, ForgeError> {
        let answer = self.answer(&[
            "pr",
            "list",
            "--head",
            branch.as_str(),
            "--state",
            "open",
            "--json",
            "url",
            "--limit",
            "1",
        ])?;
        let listed: Vec<Listed> =
            serde_json::from_str(&answer).map_err(|_| self.unreadable(&answer))?;
        listed
            .first()
            .map(|listed| self.named_by(&listed.url))
            .transpose()
    }

    fn open(&self, request: &NewPullRequest<'_>) -> Result<PrRef, ForgeError> {
        let answer = self.answer(&[
            "pr",
            "create",
            "--head",
            request.head.as_str(),
            "--base",
            request.base,
            "--title",
            request.title,
            "--body",
            request.body,
        ])?;
        let url = answer.lines().rev().find(|line| !line.trim().is_empty());
        self.named_by(url.unwrap_or_default())
    }

    fn state(&self, pull_request: &PrRef) -> Result<PrState, ForgeError> {
        let (repository, number) = pull_request
            .as_str()
            .rsplit_once('#')
            .ok_or_else(|| self.unreadable(pull_request.as_str()))?;
        let answer = self.answer(&[
            "pr", "view", number, "--repo", repository, "--json", "state",
        ])?;
        let viewed: Viewed = serde_json::from_str(&answer).map_err(|_| self.unreadable(&answer))?;
        match viewed.state.as_str() {
            "OPEN" => Ok(PrState::Open),
            "MERGED" => Ok(PrState::Merged),
            "CLOSED" => Ok(PrState::Closed),
            _ => Err(self.unreadable(&answer)),
        }
    }
}
