//! When an item gets an issue in the tracker, and in which repository.

use crate::item::{ExternalRef, ItemRepository, Severity, Stage};
use crate::repo::{RemoteUrl, RepoId};
use crate::settings::TrackerSettings;
use crate::testing::settings;
use crate::tracker::{Publication, PublishCase, PublishDecision, TrackerRepo, decide_publish};

/// A project of three repositories, two of them tracked, publishing `when` from `min_severity`.
fn tracker(when: &str, min_severity: &str) -> TrackerSettings {
    settings(&format!(
        r#"{{"repos":[{{"id":"widgets","remote":"https://github.com/acme/widgets"}},
                     {{"id":"gadgets","remote":"https://github.com/acme/gadgets"}},
                     {{"id":"tools","remote":"https://github.com/acme/tools"}}],
            "tracker":{{"kind":"github",
                        "board":{{"owner":"acme","number":3,"owner_type":"organization"}},
                        "repos":["acme/widgets","acme/gadgets"],
                        "default_repo":"acme/widgets","reader":"alice",
                        "publish":{{"when":"{when}","min_severity":"{min_severity}"}}}}}}"#
    ))
    .tracker()
    .unwrap()
    .clone()
}

fn repo(text: &str) -> TrackerRepo {
    TrackerRepo::parse(text).unwrap()
}

/// One case of the rule, on an open, unpublished item of the `widgets` repository with no
/// severity, that nobody claims or asks to publish.
#[derive(Clone)]
struct Case {
    reference: Option<&'static str>,
    stage: Stage,
    claiming: bool,
    severity: Option<Severity>,
    asked: bool,
    repository: ItemRepository,
}

fn open_item() -> Case {
    Case {
        reference: None,
        stage: Stage::Open,
        claiming: false,
        severity: None,
        asked: false,
        repository: ItemRepository::Listed(RepoId::parse("widgets").unwrap()),
    }
}

fn decide(case: &Case, tracker: &TrackerSettings) -> PublishDecision {
    let reference = case.reference.map(|text| ExternalRef::parse(text).unwrap());
    let publication = tracker.publication(reference.as_ref());
    decide_publish(
        &PublishCase {
            publication: &publication,
            stage: case.stage,
            claiming: case.claiming,
            severity: case.severity,
            asked: case.asked,
            repository: &case.repository,
        },
        tracker,
    )
}

fn now() -> PublishDecision {
    PublishDecision::Now(repo("acme/widgets"))
}

#[test]
fn claimed_or_severity_publishes_a_claimed_item_or_one_at_least_as_severe_as_the_minimum() {
    let rule = tracker("claimed_or_severity", "S3");
    let rows: Vec<(&str, Case, PublishDecision)> = vec![
        (
            "an open item with no severity waits",
            open_item(),
            PublishDecision::Later,
        ),
        (
            "an item being claimed is published, whatever its severity",
            Case {
                claiming: true,
                severity: Some(Severity::S4),
                ..open_item()
            },
            now(),
        ),
        (
            "a claimed item is published",
            Case {
                stage: Stage::Claimed,
                ..open_item()
            },
            now(),
        ),
        (
            "an item in review is published",
            Case {
                stage: Stage::InReview,
                ..open_item()
            },
            now(),
        ),
        (
            "an item ready for QA is published",
            Case {
                stage: Stage::ReadyForQa,
                ..open_item()
            },
            now(),
        ),
        (
            "a closed item is never published",
            Case {
                stage: Stage::Closed,
                severity: Some(Severity::S1),
                asked: true,
                ..open_item()
            },
            PublishDecision::Never,
        ),
        (
            "the minimum severity is published",
            Case {
                severity: Some(Severity::S3),
                ..open_item()
            },
            now(),
        ),
        (
            "a severity below the minimum waits",
            Case {
                severity: Some(Severity::S4),
                ..open_item()
            },
            PublishDecision::Later,
        ),
        (
            "an item a member asks to publish is published",
            Case {
                asked: true,
                ..open_item()
            },
            now(),
        ),
    ];
    for (what, case, expected) in rows {
        assert_eq!(decide(&case, &rule), expected, "{what}");
    }
}

#[test]
fn the_minimum_severity_is_the_projects() {
    let rule = tracker("claimed_or_severity", "S1");
    let case = Case {
        severity: Some(Severity::S2),
        ..open_item()
    };
    assert_eq!(decide(&case, &rule), PublishDecision::Later);
}

#[test]
fn always_publishes_every_open_item() {
    let rule = tracker("always", "S3");
    assert_eq!(decide(&open_item(), &rule), now());
    let closed = Case {
        stage: Stage::Closed,
        ..open_item()
    };
    assert_eq!(decide(&closed, &rule), PublishDecision::Never);
}

#[test]
fn an_item_whose_reference_names_any_issue_is_never_published_again() {
    let rule = tracker("always", "S3");
    let published = |text: &str| Publication::Published(ExternalRef::parse(text).unwrap());
    let untracked = |text: &str| Publication::Untracked(ExternalRef::parse(text).unwrap());
    for (reference, publication) in [
        ("gh:acme/gadgets#9", published("gh:acme/gadgets#9")),
        ("gh:other/widgets#9", untracked("gh:other/widgets#9")),
    ] {
        let parsed = ExternalRef::parse(reference).unwrap();
        assert_eq!(rule.publication(Some(&parsed)), publication, "{reference}");
        let case = Case {
            reference: Some(reference),
            claiming: true,
            asked: true,
            ..open_item()
        };
        assert_eq!(decide(&case, &rule), PublishDecision::Never, "{reference}");
    }
    assert_eq!(rule.publication(None), Publication::Unpublished);
}

#[test]
fn an_issue_goes_to_the_items_own_repository_when_tracked_and_else_to_the_default() {
    let rule = tracker("always", "S3");
    let rows = [
        (
            ItemRepository::Listed(RepoId::parse("gadgets").unwrap()),
            "acme/gadgets",
        ),
        (
            ItemRepository::Listed(RepoId::parse("tools").unwrap()),
            "acme/widgets",
        ),
        (
            ItemRepository::Unlisted(RemoteUrl::parse("https://github.com/other/thing").unwrap()),
            "acme/widgets",
        ),
        (ItemRepository::Unnamed, "acme/widgets"),
    ];
    for (repository, expected) in rows {
        let case = Case {
            repository: repository.clone(),
            ..open_item()
        };
        assert_eq!(
            decide(&case, &rule),
            PublishDecision::Now(repo(expected)),
            "{repository:?}"
        );
    }
}
