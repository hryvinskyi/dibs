//! The port every agent host is reached through: an adapter turns the host's native hook input
//! into a neutral event and a neutral outcome into the host's native reply.
//!
//! An adapter is pure. It reads no file, clock or network and keeps no state, so the same input
//! always gives the same event and the same outcome always gives the same reply.

use std::fmt;
use std::path::Path;
use std::time::Duration;

use thiserror::Error;

use crate::capabilities::Capabilities;
use crate::event::HostEvent;
use crate::outcome::GuardOutcome;
use crate::push::McpExtension;

/// A host's id: the name `yw hook <host> <event>` takes and the agent label its sessions report.
/// It is 1 to 32 characters of lowercase ASCII letters, digits and `-`, starting with a letter or
/// digit; the conformance kit checks that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HostId(&'static str);

impl HostId {
    /// The id.
    pub const fn new(id: &'static str) -> Self {
        Self(id)
    }

    /// The id as text.
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

impl fmt::Display for HostId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// What the hook process prints on standard output and standard error, and the status it exits
/// with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostReply {
    /// Standard output.
    pub stdout: Vec<u8>,
    /// Standard error: what a host shows its person of a hook whose output it reads as a value.
    pub stderr: Vec<u8>,
    /// The exit status.
    pub exit: u8,
}

impl HostReply {
    /// Nothing printed, exit `0`: the form of "no objection" every command hook understands.
    pub fn empty() -> Self {
        Self::stdout(Vec::new())
    }

    /// `stdout` on standard output, nothing on standard error, exit `0`.
    pub fn stdout(stdout: Vec<u8>) -> Self {
        Self {
            stdout,
            stderr: Vec::new(),
            exit: 0,
        }
    }
}

/// Where a host makes a worktree of its own, which the guard makes in its place when the pool of
/// worktrees cannot serve one: `<top of the repository>/<dir>/<label>`, on a new branch
/// `<branch_prefix><label>` from the commit checked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnWorktrees {
    /// The directory the host's worktrees live in, relative to the top of the repository, with
    /// `/` separators.
    pub dir: &'static str,
    /// What the name of a worktree's branch starts with.
    pub branch_prefix: &'static str,
}

impl OwnWorktrees {
    /// Whether `dir` is a relative path that stays inside the repository: not empty, no root, no
    /// `..` and no `.` component.
    pub fn is_inside(&self) -> bool {
        let dir = Path::new(self.dir);
        !self.dir.is_empty()
            && !self.dir.starts_with('/')
            && !self.dir.contains('\\')
            && dir.is_relative()
            && self
                .dir
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..")
    }
}

/// How a host that serves worktrees waits for one, declared by its adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorktreeTerms {
    /// How long the host waits for the hook that answers a wanted worktree before it gives up.
    pub hook_timeout: Duration,
    /// Where the host would make a worktree of its own.
    pub own: OwnWorktrees,
}

impl WorktreeTerms {
    /// The timeout yw's integrations give the hook that answers a wanted worktree: long enough to
    /// wait for a worktree to be freed and to reset it. `cargo xtask integrations` writes it into
    /// the hook configuration of every integration that declares where it goes, so the two cannot
    /// drift.
    pub const HOOK_TIMEOUT: Duration = Duration::from_secs(900);

    /// How long the guard leaves itself out of the hook's timeout to answer: a minute, so that a
    /// take that runs to its deadline still answers before the host gives up.
    pub const MARGIN: Duration = Duration::from_secs(60);

    /// How long a take may run: the hook's timeout less [`Self::MARGIN`].
    pub fn deadline(&self) -> Duration {
        self.hook_timeout.saturating_sub(Self::MARGIN)
    }
}

/// Why a host's input could not be read as an event.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    /// The host has no event of this name, or none the guard listens to.
    #[error("the event '{0}' is not one this host sends to yw")]
    UnknownEvent(String),
    /// The input is not in the host's format.
    #[error("the hook input could not be read: {0}")]
    Malformed(String),
    /// The input is in a version of the format this yw does not read.
    #[error("the hook input uses protocol {0}, which this yw does not read; update yw")]
    UnsupportedProtocol(u64),
}

/// Something on this machine that shows a host's integration is installed, checked by
/// `yw doctor`. The adapter names it; the command line looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    /// A program on the `PATH`.
    Program {
        /// Its name, without an extension.
        name: &'static str,
        /// What it stands for, shown with the result.
        meaning: &'static str,
    },
    /// A file or directory under the person's home directory, at any of several paths: the first
    /// that exists is the one found.
    HomePath {
        /// The paths relative to the home directory, with `/` separators, in the order they are
        /// looked at.
        paths: &'static [&'static str],
        /// What it stands for, shown with the result.
        meaning: &'static str,
    },
}

/// One agent host.
pub trait HostAdapter: Send + Sync {
    /// The host's id.
    fn id(&self) -> HostId;

    /// What the host can carry.
    fn capabilities(&self) -> Capabilities;

    /// Reads the host's input for the event named `event` (the name the host's hook
    /// configuration passes to `yw hook <host> <event>`).
    ///
    /// # Errors
    /// [`ParseError`] when the event is not one of the host's or the input is not in its format.
    fn parse(&self, event: &str, input: &[u8]) -> Result<HostEvent, ParseError>;

    /// The host's reply carrying `outcome` for the event named `event`: the same name
    /// [`parse`](Self::parse) was given, whether or not the input could be read, so a host whose
    /// reply names its event can still answer an input it could not read. A name the host does
    /// not send gets a reply every one of its events accepts.
    fn render(&self, event: &str, outcome: &GuardOutcome) -> HostReply;

    /// What shows the host's integration is installed on a machine; nothing by default.
    fn probes(&self) -> Vec<Probe> {
        Vec::new()
    }

    /// The environment variable through which the host gives a process it starts — a tool server,
    /// a shell command — its id of the session that process runs in, the same id its hooks are
    /// given; by default the one its push extension names, and none without one.
    fn session_var(&self) -> Option<&'static str> {
        self.push_extension()
            .and_then(|extension| extension.session_var())
    }

    /// The field of a tool call's `_meta` through which the host tells the tool server the session
    /// that calls, as the id its hooks are given: for a host that names no session in the tool
    /// server's environment. None by default.
    fn session_field(&self) -> Option<&'static str> {
        None
    }

    /// The environment variable through which the host gives the processes it starts through a
    /// shell — its hooks, the session's commands — the id of its own process, in which a new
    /// session can start without a new process; none by default. A tool server the host starts
    /// directly has that process as its parent.
    fn process_var(&self) -> Option<&'static str> {
        None
    }

    /// What the brief says first when the host's integration starts the program by its older
    /// name: how to have it start the program by its own.
    fn started_by_older_name(&self) -> &'static str {
        crate::wording::STARTED_BY_OLDER_NAME
    }

    /// What the host adds to the tool server to wake a session waiting for its person: present
    /// exactly when [`Capabilities::push_to_idle`] is set. None by default.
    fn push_extension(&self) -> Option<Box<dyn McpExtension>> {
        None
    }

    /// How the host waits for a worktree and where it would make one itself: present exactly when
    /// [`Capabilities::serves_worktrees`] is set. None by default.
    fn worktree_terms(&self) -> Option<WorktreeTerms> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_take_leaves_a_minute_of_the_hooks_timeout_to_answer() {
        let own = OwnWorktrees {
            dir: "tool/worktrees",
            branch_prefix: "worktree-",
        };
        let terms = WorktreeTerms {
            hook_timeout: Duration::from_secs(900),
            own,
        };
        assert_eq!(terms.deadline(), Duration::from_secs(840));
        let short = WorktreeTerms {
            hook_timeout: Duration::from_secs(30),
            own,
        };
        assert_eq!(short.deadline(), Duration::ZERO);
    }

    #[test]
    fn a_hosts_own_worktrees_live_inside_the_repository() {
        let own = |dir| OwnWorktrees {
            dir,
            branch_prefix: "w-",
        };
        assert!(own("tool/worktrees").is_inside());
        assert!(own("worktrees").is_inside());
        for outside in ["", "/tmp/w", "../w", "a/../../w", "a//b", "./w", "a\\b"] {
            assert!(!own(outside).is_inside(), "{outside}");
        }
    }
}
