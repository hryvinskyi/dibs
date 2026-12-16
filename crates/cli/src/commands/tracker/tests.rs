use std::cell::RefCell;
use std::io;

use time::macros::datetime;
use yw_client::api::{TokenWrites, TrackerPass, TrackerTokenStatus, WrittenStatus};
use yw_domain::handle::Handle;
use yw_domain::member::ExternalLogin;

use super::*;

const SECRET: &str = "ghp_madeUpBobToken000000000000000000002";

/// A runner that answers what the test scripted and remembers what it was asked to run.
struct Scripted {
    answer: RefCell<Option<io::Result<Ran>>>,
    ran: RefCell<Vec<String>>,
}

impl Scripted {
    fn answering(answer: io::Result<Ran>) -> Self {
        Self {
            answer: RefCell::new(Some(answer)),
            ran: RefCell::new(Vec::new()),
        }
    }
}

impl CommandRunner for Scripted {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<Ran> {
        self.ran
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        self.answer
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Err(io::Error::other("asked twice")))
    }
}

#[test]
fn with_from_gh_the_token_is_what_gh_auth_token_prints() {
    let runner = Scripted::answering(Ok(Ran {
        success: true,
        stdout: format!("{SECRET}\n").into_bytes(),
    }));
    let token = token_from_gh(&runner).unwrap();
    assert_eq!(token.expose(), SECRET);
    assert_eq!(*runner.ran.borrow(), ["gh auth token"]);
}

#[test]
fn gh_that_fails_is_missing_or_prints_nothing_is_a_sentence_saying_what_to_do() {
    let cases: [(&str, io::Result<Ran>, &str); 3] = [
        (
            "gh is not signed in",
            Ok(Ran {
                success: false,
                stdout: Vec::new(),
            }),
            "gh auth login",
        ),
        (
            "gh is not installed",
            Err(io::Error::new(io::ErrorKind::NotFound, "no such file")),
            "yw tracker token set <",
        ),
        (
            "gh prints nothing",
            Ok(Ran {
                success: true,
                stdout: b"\n".to_vec(),
            }),
            "gh auth login",
        ),
    ];
    for (case, answer, advice) in cases {
        let failure = token_from_gh(&Scripted::answering(answer)).unwrap_err();
        assert!(
            failure.message.contains(advice),
            "{case}: {}",
            failure.message
        );
    }
}

fn status(state: &str) -> TrackerTokenStatus {
    TrackerTokenStatus {
        state: state.to_owned(),
        login: Some(ExternalLogin::parse("bob-gh").unwrap()),
        scopes: Some(vec!["repo".to_owned(), "project".to_owned()]),
        set_at: Some(datetime!(2026-03-02 09:00:00 UTC)),
        last_used_at: None,
        refused_at: None,
        refused_reason: None,
    }
}

#[test]
fn each_standing_of_a_token_reads_as_what_it_means_and_what_to_do() {
    let refused = TrackerTokenStatus {
        refused_at: Some(datetime!(2026-03-02 10:00:00 UTC)),
        refused_reason: Some("refused".to_owned()),
        ..status("refused")
    };
    let narrow = TrackerTokenStatus {
        refused_reason: Some("missing_permission".to_owned()),
        ..refused.clone()
    };
    let unreported = TrackerTokenStatus {
        scopes: None,
        ..status("usable")
    };
    let none = TrackerTokenStatus {
        login: None,
        scopes: None,
        set_at: None,
        ..status("none")
    };
    let cases: [(&str, TrackerTokenStatus, &[&str]); 6] = [
        ("usable", status("usable"), &["bob-gh", "repo, project"]),
        (
            "scopes not reported",
            unreported,
            &["bob-gh", "does not report"],
        ),
        ("refused", refused, &["refused", "yw tracker token set"]),
        (
            "a permission missing",
            narrow,
            &["permission", "yw tracker token set"],
        ),
        (
            "under another key",
            status("set_again"),
            &["set it again", "yw tracker token set"],
        ),
        ("none", none, &["No GitHub token", "yw tracker token set"]),
    ];
    for (case, given, parts) in cases {
        let text = status_text(&given);
        for part in parts {
            assert!(text.contains(part), "{case}: {text}");
        }
    }
}

/// The status of a project whose ingest last stopped for `reason`.
fn stopped(reason: &str) -> TrackerStatus {
    TrackerStatus {
        actions: std::collections::BTreeMap::new(),
        paused: Vec::new(),
        passes: [(
            "ingest".to_owned(),
            TrackerPass {
                last_ended_at: Some(datetime!(2026-03-02 09:00:00 UTC)),
                stopped: Some(TrackerPassStop {
                    reason: reason.to_owned(),
                    at: datetime!(2026-03-02 09:00:00 UTC),
                    resumes_at: Some("comments acme/widgets".to_owned()),
                }),
                unread: Vec::new(),
                cursors: std::collections::BTreeMap::new(),
            },
        )]
        .into(),
        needs_attention: Vec::new(),
        writes: Vec::new(),
        statuses: Vec::new(),
    }
}

#[test]
fn a_reading_pass_that_stopped_early_says_why_and_what_to_do() {
    for (reason, parts) in [
        (
            "no_reader_token",
            &[
                "ingest",
                "stopped",
                "no usable token",
                "yw tracker token set",
                "starts at \"comments acme/widgets\"",
            ][..],
        ),
        (
            "reader_allowance",
            &["ingest", "stopped", "allowance", "comments acme/widgets"][..],
        ),
    ] {
        let text = writes_text(&stopped(reason));
        for part in parts {
            assert!(text.contains(part), "{reason}: {text}");
        }
    }
}

#[test]
fn the_forges_pass_names_what_it_could_not_read_and_where_each_repositorys_listing_left_off() {
    let status = TrackerStatus {
        actions: std::collections::BTreeMap::new(),
        paused: Vec::new(),
        passes: [(
            "forge".to_owned(),
            TrackerPass {
                last_ended_at: Some(datetime!(2026-03-02 09:00:00 UTC)),
                stopped: None,
                unread: vec!["reviews acme/widgets".to_owned()],
                cursors: [("acme/widgets".to_owned(), "2026-03-02T08:58:00Z".to_owned())].into(),
            },
        )]
        .into(),
        needs_attention: Vec::new(),
        writes: Vec::new(),
        statuses: Vec::new(),
    };
    let text = writes_text(&status);
    for part in [
        "could not read",
        "reviews acme/widgets",
        "acme/widgets",
        "2026-03-02T08:58:00Z",
    ] {
        assert!(text.contains(part), "{text}");
    }
}

#[test]
fn a_write_on_a_pull_request_no_item_names_is_shown_by_its_pull_request() {
    let action = TrackerAction {
        id: 9,
        kind: "comment".to_owned(),
        state: "failed".to_owned(),
        item: None,
        target: Some(yw_client::api::TrackerActionTarget {
            repo: "acme/widgets".to_owned(),
            number: 12,
        }),
        author: None,
        attempts: 5,
        reason: None,
        updated_at: datetime!(2026-03-02 09:00:00 UTC),
    };
    assert!(
        action_line(&action).contains("acme/widgets#12"),
        "{}",
        action_line(&action)
    );
}

#[test]
fn the_status_names_each_tokens_writes_in_the_last_hour_and_each_commit_status_written() {
    let status = TrackerStatus {
        actions: std::collections::BTreeMap::new(),
        paused: Vec::new(),
        passes: std::collections::BTreeMap::new(),
        needs_attention: Vec::new(),
        writes: vec![TokenWrites {
            member: Handle::parse("alice").unwrap(),
            last_hour: 12,
        }],
        statuses: vec![WrittenStatus {
            repo: "acme/widgets".to_owned(),
            sha: "abc1234def0000000000000000000000000000ff".to_owned(),
            context: "dibs".to_owned(),
            state: "failure".to_owned(),
            description: "A freezing action is in progress until 10:00 UTC.".to_owned(),
            written_at: datetime!(2026-03-02 09:00:00 UTC),
        }],
    };
    let text = writes_text(&status);
    for part in [
        "alice",
        "12",
        "400",
        "acme/widgets@abc1234",
        "dibs",
        "failure",
        "A freezing action is in progress until 10:00 UTC.",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
}
