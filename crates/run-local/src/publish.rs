//! Putting a run's work where a person can take it: on top of the base, pushed, with one pull
//! request.

use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_run::{Forge, ForgeError, NewPullRequest, Workplace};

use crate::trees::{TreeError, Trees};

/// What publishing came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Publication {
    /// The work was moved onto this commit of the base, so its checks say nothing about it any
    /// more: they run again before it is published.
    Rebased(CommitSha),
    /// The pull request is open.
    Opened(PrRef),
}

/// Why the work was not published.
#[derive(Debug, Error)]
pub enum PublishError {
    /// Git did not do its part.
    #[error(transparent)]
    Tree(#[from] TreeError),
    /// The forge did not.
    #[error(transparent)]
    Forge(#[from] ForgeError),
}

/// Publishes runs' work.
pub struct Publisher<'a> {
    trees: &'a Trees,
    forge: &'a dyn Forge,
}

impl<'a> Publisher<'a> {
    /// Publishes with git through `trees` and pull requests on `forge`.
    pub fn new(trees: &'a Trees, forge: &'a dyn Forge) -> Self {
        Self { trees, forge }
    }

    /// Commits what is left in the run's tree, puts it on top of `base`, pushes it, and opens its
    /// pull request with `title` and `body`, unless one is open for its branch already. So a run that
    /// publishes again, after a crash or an answer that never came, never opens a second one.
    ///
    /// # Errors
    /// [`PublishError`] when git or the forge does not do its part.
    pub fn publish(
        &self,
        place: &Workplace,
        base: &str,
        title: &str,
        body: &str,
    ) -> Result<Publication, PublishError> {
        self.trees.commit(&place.tree, title)?;
        if let Some(onto) = self.trees.rebase(&place.tree, base)? {
            return Ok(Publication::Rebased(onto));
        }
        self.trees.push(&place.tree, &place.branch, base)?;
        if let Some(open) = self.forge.open_pull_request(&place.branch)? {
            return Ok(Publication::Opened(open));
        }
        let request = NewPullRequest {
            head: &place.branch,
            base: self.trees.forge_branch(base)?,
            title,
            body,
        };
        match self.forge.open(&request) {
            Ok(opened) => Ok(Publication::Opened(opened)),
            Err(error) => match self.forge.open_pull_request(&place.branch)? {
                Some(opened) => Ok(Publication::Opened(opened)),
                None => Err(error.into()),
            },
        }
    }
}
