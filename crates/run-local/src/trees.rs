//! The tree a run works in: a git worktree of the checkout, on a branch of its own.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use thiserror::Error;

use yw_domain::commit::{CommitSha, CommitShaError};
use yw_domain::handle::Handle;
use yw_domain::radar::{BranchName, BranchNameError};
use yw_run::{RunKey, Workplace};

/// How many branches one item may have from attempts before this one.
const MOST_ATTEMPTS: u32 = 100;

/// How much of an item's title its branch keeps.
const TITLE_CHARS: usize = 40;

/// Why something could not be done with a tree.
#[derive(Debug, Error)]
pub enum TreeError {
    /// Git could not be started.
    #[error("git could not be run: {0}")]
    NotRun(#[from] io::Error),
    /// Git refused.
    #[error("git {command} failed: {said}")]
    Refused {
        /// Git's command.
        command: String,
        /// What git said.
        said: String,
    },
    /// Git named a commit by something that is no commit's name.
    #[error(transparent)]
    Commit(#[from] CommitShaError),
    /// A branch cannot have this name.
    #[error(transparent)]
    Branch(#[from] BranchNameError),
    /// The work does not go onto the base without a person: these files conflict.
    #[error("the work conflicts with the base in {}", .0.join(", "))]
    Conflict(Vec<String>),
    /// Every name for the branch is taken.
    #[error("the branch {0} and every numbered one after it are taken by earlier attempts")]
    NoNameLeft(BranchName),
}

/// The branch of `member`'s work on the item `item`, with as much of its title as reads well: its
/// words in the letters and digits of ASCII, an apostrophe dropped rather than splitting a word, and
/// nothing of a title that has none.
///
/// # Errors
/// [`TreeError::Branch`] when that is no branch name.
pub fn branch_for(member: &Handle, item: &str, title: &str) -> Result<BranchName, TreeError> {
    let mut slug = String::new();
    let title = title.replace(['\'', '\u{2019}'], "");
    for word in title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        if slug.len() + 1 + word.len() > TITLE_CHARS {
            break;
        }
        slug.push('-');
        slug.push_str(&word.to_ascii_lowercase());
    }
    Ok(BranchName::parse(&format!("{member}/{item}{slug}"))?)
}

/// The trees of one checkout's runs.
#[derive(Debug, Clone)]
pub struct Trees {
    checkout: PathBuf,
    root: PathBuf,
}

impl Trees {
    /// The trees of the runs of `checkout`, each a directory of `root`, which lies outside it.
    pub fn new(checkout: &Path, root: &Path) -> Self {
        Self {
            checkout: checkout.to_path_buf(),
            root: root.to_path_buf(),
        }
    }

    /// Makes the tree of `run` on a new branch from `base`, brought up to date first when it is a
    /// remote's. The branch is `branch`, or that with a number after it when an earlier attempt left
    /// one. A tree already made for the run is answered as it is.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot make it.
    pub fn make(
        &self,
        run: &RunKey,
        branch: &BranchName,
        base: &str,
    ) -> Result<Workplace, TreeError> {
        let tree = self.root.join(run.as_str());
        if tree.exists() {
            let branch = BranchName::parse(&git(&tree, ["symbolic-ref", "--short", "HEAD"])?)?;
            let base = CommitSha::parse(&git(&tree, ["merge-base", "HEAD", base])?)?;
            return Ok(Workplace { tree, branch, base });
        }
        self.refresh(base)?;
        let branch = self.free(branch)?;
        let from = git(
            &self.checkout,
            ["rev-parse", "--verify", &format!("{base}^{{commit}}")],
        )?;
        git(
            &self.checkout,
            [
                OsStr::new("worktree"),
                OsStr::new("add"),
                OsStr::new("--quiet"),
                OsStr::new("--no-track"),
                OsStr::new("-b"),
                OsStr::new(branch.as_str()),
                tree.as_os_str(),
                OsStr::new(&from),
            ],
        )?;
        Ok(Workplace {
            tree,
            branch,
            base: CommitSha::parse(&from)?,
        })
    }

    /// Fetches `base` when it is a remote's branch.
    fn refresh(&self, base: &str) -> Result<(), TreeError> {
        if let (Some(remote), branch) = self.split(base)? {
            git(&self.checkout, ["fetch", "--quiet", &remote, branch])?;
        }
        Ok(())
    }

    /// The remote `base` is a branch of, if it is one, and the branch's name there.
    fn split<'b>(&self, base: &'b str) -> Result<(Option<String>, &'b str), TreeError> {
        if let Some((remote, branch)) = base.split_once('/')
            && git(&self.checkout, ["remote"])?
                .lines()
                .any(|known| known == remote)
        {
            return Ok((Some(remote.to_owned()), branch));
        }
        Ok((None, base))
    }

    /// The remote a branch published against `base` is pushed to: the one `base` is a branch of,
    /// else `origin`.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes.
    pub fn remote_of(&self, base: &str) -> Result<String, TreeError> {
        Ok(self.split(base)?.0.unwrap_or_else(|| "origin".to_owned()))
    }

    /// The name of the branch `base` is on the forge.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes.
    pub fn forge_branch<'b>(&self, base: &'b str) -> Result<&'b str, TreeError> {
        Ok(self.split(base)?.1)
    }

    /// Puts the work of `tree` on top of `base` as it is now. Answers the commit it went onto when
    /// that moved the work, and none when the work was on top of it already. On a conflict the tree
    /// is left as it was before. The repository's hooks do not run, as for a commit.
    ///
    /// # Errors
    /// [`TreeError::Conflict`] naming the files, or [`TreeError`] when git cannot do it.
    pub fn rebase(&self, tree: &Path, base: &str) -> Result<Option<CommitSha>, TreeError> {
        self.refresh(base)?;
        let onto = git(
            tree,
            ["rev-parse", "--verify", &format!("{base}^{{commit}}")],
        )?;
        if git(tree, ["merge-base", "HEAD", &onto])? == onto {
            return Ok(None);
        }
        let rebased = run(
            tree,
            ["-c", "core.hooksPath=/dev/null", "rebase", "--quiet", &onto],
        )?;
        if !rebased.status.success() {
            let files = git(tree, ["diff", "--name-only", "--diff-filter=U"])?;
            git(tree, ["rebase", "--abort"])?;
            return Err(TreeError::Conflict(
                files.lines().map(str::to_owned).collect(),
            ));
        }
        Ok(Some(CommitSha::parse(&onto)?))
    }

    /// Pushes the branch of `tree` to the remote of `base`, `origin` when `base` is no remote's,
    /// replacing what an earlier push of it left there and nothing anybody else pushed.
    ///
    /// Only the hooks in the repository's own git directory run, where no branch can put one: a
    /// hook among the files of the tree may be the agent's, and it would run with the person's
    /// access to the remote.
    ///
    /// # Errors
    /// [`TreeError`] when git does not push.
    pub fn push(&self, tree: &Path, branch: &BranchName, base: &str) -> Result<(), TreeError> {
        let remote = self.remote_of(base)?;
        let common = PathBuf::from(git(
            tree,
            ["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?);
        let hooks = format!("core.hooksPath={}", common.join("hooks").display());
        git(
            tree,
            [
                "-c",
                &hooks,
                "push",
                "--quiet",
                "--force-with-lease",
                &remote,
                &format!("HEAD:refs/heads/{branch}"),
            ],
        )?;
        Ok(())
    }

    /// `wanted`, or the first of `wanted-2`, `wanted-3`, … that no branch has.
    fn free(&self, wanted: &BranchName) -> Result<BranchName, TreeError> {
        for attempt in 1..=MOST_ATTEMPTS {
            let name = match attempt {
                1 => wanted.clone(),
                _ => BranchName::parse(&format!("{wanted}-{attempt}"))?,
            };
            let taken = run(
                &self.checkout,
                [
                    "show-ref",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{name}"),
                ],
            )?;
            if !taken.status.success() {
                return Ok(name);
            }
        }
        Err(TreeError::NoNameLeft(wanted.clone()))
    }

    /// Commits everything in `tree` that is not committed yet, and answers the commit its branch is
    /// at then. The repository's own hooks do not run: they can be files of the tree, which an
    /// agent may have written, and the project's checks judge the work.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot commit.
    pub fn commit(&self, tree: &Path, message: &str) -> Result<CommitSha, TreeError> {
        git(tree, ["add", "--all"])?;
        if !git(tree, ["status", "--porcelain"])?.is_empty() {
            git(
                tree,
                [
                    "-c",
                    "core.hooksPath=/dev/null",
                    "commit",
                    "--quiet",
                    "--message",
                    message,
                ],
            )?;
        }
        Ok(CommitSha::parse(&git(tree, ["rev-parse", "HEAD"])?)?)
    }

    /// Whether `tree` is exactly the commit `at`: nothing changed, added or committed since.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn is_at(&self, tree: &Path, at: &CommitSha) -> Result<bool, TreeError> {
        let head = CommitSha::parse(&git(tree, ["rev-parse", "HEAD"])?)?;
        Ok(head == *at && git(tree, ["status", "--porcelain"])?.is_empty())
    }

    /// What `tree` changes against `base`, committed.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say.
    pub fn diff(&self, tree: &Path, base: &CommitSha) -> Result<String, TreeError> {
        git(
            tree,
            [
                "diff",
                "--no-color",
                "--no-ext-diff",
                &format!("{base}..HEAD"),
            ],
        )
    }

    /// Takes `tree` back to the commit `at`: whatever was changed or added since is gone. Files git
    /// ignores stay.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn restore(&self, tree: &Path, at: &CommitSha) -> Result<(), TreeError> {
        git(tree, ["reset", "--quiet", "--hard", at.as_str()])?;
        git(tree, ["clean", "--quiet", "--force", "-d"])?;
        Ok(())
    }

    /// Removes the tree of a run and keeps its branch. Git refuses while the tree holds work that
    /// is not committed, so none is lost.
    ///
    /// # Errors
    /// [`TreeError`] when git does not remove it.
    pub fn remove(&self, tree: &Path) -> Result<(), TreeError> {
        git(
            &self.checkout,
            [
                OsStr::new("worktree"),
                OsStr::new("remove"),
                tree.as_os_str(),
            ],
        )?;
        Ok(())
    }
}

/// What git prints for `arguments` in `dir`, without the line's end.
fn git<A: AsRef<OsStr>>(
    dir: &Path,
    arguments: impl IntoIterator<Item = A>,
) -> Result<String, TreeError> {
    let arguments: Vec<A> = arguments.into_iter().collect();
    let output = run(dir, &arguments)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned());
    }
    let command = arguments
        .iter()
        .map(|argument| argument.as_ref().to_string_lossy())
        .find(|argument| !argument.starts_with('-') && !argument.contains('='))
        .map(std::borrow::Cow::into_owned)
        .unwrap_or_default();
    Err(TreeError::Refused {
        command,
        said: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

/// Runs git in `dir`, asking nobody anything.
fn run<A: AsRef<OsStr>>(dir: &Path, arguments: impl IntoIterator<Item = A>) -> io::Result<Output> {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(arguments)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(title: &str) -> String {
        let member = Handle::parse("alice").unwrap();
        branch_for(&member, "42", title).unwrap().to_string()
    }

    #[test]
    fn a_branch_is_named_by_member_item_and_as_much_title_as_reads_well() {
        assert_eq!(branch("Refund: charge 0 €!"), "alice/42-refund-charge-0");
        assert_eq!(branch("Повернення"), "alice/42");
        assert_eq!(
            branch("Round every refund to the currency's own smallest coin"),
            "alice/42-round-every-refund-to-the-currencys-own"
        );
    }
}
