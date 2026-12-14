//! When an item gets an issue in the tracker, and in which repository.

use super::values::TrackerRepo;
use crate::item::{ExternalRef, ItemRepository, Severity, Stage};
use crate::settings::{PublishWhen, TrackerSettings};

/// What an item's reference says about its issue in the tracker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Publication {
    /// It has no reference: no issue holds it.
    Unpublished,
    /// Its reference names an issue of a repository the project tracks.
    Published(ExternalRef),
    /// Its reference names something yw does not write to.
    Untracked(ExternalRef),
}

impl Publication {
    /// The issue yw writes to, when the item has one.
    pub fn issue(&self) -> Option<&ExternalRef> {
        match self {
            Self::Published(reference) => Some(reference),
            Self::Unpublished | Self::Untracked(_) => None,
        }
    }
}

/// What the rule weighs about one item at one moment.
#[derive(Debug, Clone, Copy)]
pub struct PublishCase<'a> {
    /// What its reference says.
    pub publication: &'a Publication,
    /// Its stage.
    pub stage: Stage,
    /// Whether a member is claiming it now.
    pub claiming: bool,
    /// Its severity.
    pub severity: Option<Severity>,
    /// Whether a member asks for its issue.
    pub asked: bool,
    /// The repository it names.
    pub repository: &'a ItemRepository,
}

/// What the rule decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishDecision {
    /// Its issue is opened now, in this repository.
    Now(TrackerRepo),
    /// Not yet: a later change may publish it.
    Later,
    /// Never: it has a reference already, or its work is over.
    Never,
}

/// Whether an item is published now. An item with any reference, or a closed one, is never
/// published. Otherwise it is published when a member asks, when the project publishes every
/// item, or, publishing claimed or severe items, when it is being claimed, is at a claimed stage
/// (claimed, in review, ready for QA) or is at least as severe as the project's minimum. Its issue
/// is opened in its own repository when the project tracks it, and in the default one otherwise.
pub fn decide_publish(case: &PublishCase<'_>, tracker: &TrackerSettings) -> PublishDecision {
    if *case.publication != Publication::Unpublished || case.stage == Stage::Closed {
        return PublishDecision::Never;
    }
    let rule = tracker.publish();
    let at_a_claimed_stage = matches!(
        case.stage,
        Stage::Claimed | Stage::InReview | Stage::ReadyForQa
    );
    let severe = case
        .severity
        .is_some_and(|severity| severity <= rule.min_severity);
    let now = case.asked
        || rule.when == PublishWhen::Always
        || case.claiming
        || at_a_claimed_stage
        || severe;
    if now {
        PublishDecision::Now(issue_repository(case.repository, tracker).clone())
    } else {
        PublishDecision::Later
    }
}

/// The repository the issue of an item of `repository` is opened in: its own when the project
/// tracks it, the default one otherwise.
pub fn issue_repository<'a>(
    repository: &ItemRepository,
    tracker: &'a TrackerSettings,
) -> &'a TrackerRepo {
    let own = match repository {
        ItemRepository::Listed(id) => tracker
            .repos()
            .iter()
            .find(|tracked| tracked.id == *id)
            .map(|tracked| &tracked.repo),
        ItemRepository::Unlisted(_) | ItemRepository::Unnamed => None,
    };
    own.unwrap_or_else(|| tracker.default_repo())
}
