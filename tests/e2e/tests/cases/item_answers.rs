//! What an agent reads of the items through the built binaries: one item's answer, whatever its
//! log holds, stays within 8 KiB and keeps what matters most; a long ready list comes 20 items at
//! a time with a cursor to the next 20; and no page of the ready list or of the items exceeds
//! 16 KiB.

use serde_json::{Value, json};

use crate::harness::{Team, call};

const SETTINGS: &str = r#"
[[areas]]
name = "billing"
paths = ["src/billing/**"]

[lists]
modules = ["billing", "search"]
"#;

const REMOTE: &str = "git@example.com:acme/widgets.git";

/// The most bytes one item's answer holds.
const ITEM_LIMIT: usize = 8 * 1024;

/// The most bytes one page of a list holds.
const LIST_LIMIT: usize = 16 * 1024;

/// The size of the JSON document a command printed, written without indentation.
fn bytes(answer: &Value) -> usize {
    serde_json::to_string(answer).unwrap().len()
}

#[test]
fn an_items_answer_holds_what_matters_within_its_limit_and_says_how_many_notes_it_left_out() {
    let team = Team::start(SETTINGS);
    let work = team.checkout("work", None, REMOTE);
    let (alice, bob) = (&team.alice, &team.bob);
    let worker = team.server.add_member_as("worker", "importer");
    alice.ok(
        &work,
        &["new", "gh:acme/widgets#40", "--title", "Rate table"],
    );
    bob.ok(
        &work,
        &["new", "gh:acme/widgets#42", "--title", "Refund rounding"],
    );
    let key = "gh:acme/widgets#42";
    bob.ok(
        &work,
        &[
            "edit",
            key,
            "--severity",
            "S2",
            "--module",
            "billing",
            "--summary",
            "Refunds round half-cents down; finance wants them rounded half up.",
            "--reason",
            "triage",
        ],
    );
    for n in 1..=30 {
        let text = format!("Note {n:02}: {}", "a finding of the day. ".repeat(27));
        bob.ok(&work, &["note", key, &text]);
    }
    bob.ok(
        &work,
        &[
            "hold",
            key,
            "--needs-person",
            "--text",
            "Finance confirms the rounding rule",
        ],
    );
    bob.ok(&work, &["link", key, "gh:acme/widgets#40", "follow_up"]);
    bob.ok(&work, &["claim", key, "--area", "billing"]);
    bob.ok(
        &work,
        &["claim", "review", key, "--pr", "acme/widgets#7", "--more"],
    );
    let merge = json!({"pr": "acme/widgets#7", "base": "main", "merged_at": "2026-03-02T10:00:00Z",
                       "files": ["src/billing/refund.rs"]});
    let (merged, answer) = call(&team.server, "POST", "/v1/prs/merged", &worker, &merge);
    assert_eq!(merged, 200, "{answer}");
    bob.ok(&work, &["claim", "review", key, "--pr", "acme/widgets#8"]);

    let (code, shown) = alice.json(&work, &["item", key]);
    assert_eq!(code, Some(0), "{shown}");
    assert!(bytes(&shown) <= ITEM_LIMIT, "{} bytes", bytes(&shown));
    assert_eq!(shown["item"]["title"], "Refund rounding", "{shown}");
    assert_eq!(shown["claim"]["holder"], "bob");
    let context = &shown["context"];
    assert_eq!(context["severity"], "S2", "{context}");
    assert_eq!(context["module"], "billing");
    assert_eq!(
        context["summary"],
        "Refunds round half-cents down; finance wants them rounded half up."
    );
    assert_eq!(
        context["holds"][0]["text"],
        "Finance confirms the rounding rule"
    );
    assert_eq!(context["links"][0]["kind"], "follow_up");
    assert_eq!(
        context["pull_requests"],
        json!([{"pr": "acme/widgets#7", "state": "merged"},
               {"pr": "acme/widgets#8", "state": "open"}])
    );
    let notes: Vec<&str> = context["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| &note["text"].as_str().unwrap()[..7])
        .collect();
    assert!(!notes.is_empty(), "{context}");
    let newest: Vec<String> = (1..=30)
        .rev()
        .take(notes.len())
        .map(|n| format!("Note {n:02}"))
        .collect();
    assert_eq!(notes, newest, "the newest notes come first");
    assert_eq!(context["notes_left_out"], 30 - notes.len(), "{context}");
}

#[test]
fn a_long_ready_list_comes_twenty_at_a_time_in_order_and_no_page_exceeds_its_limit() {
    let team = Team::start(SETTINGS);
    let work = team.checkout("work", None, REMOTE);
    let board = team.server.add_member_as("board", "importer");
    let items: Vec<Value> = (1..=150)
        .map(|n| {
            json!({"ref": format!("gh:acme/widgets#{n}"),
                   "title": format!("Item {n:03}: {}", "a title of some length ".repeat(7)),
                   "areas_hint": ["billing"]})
        })
        .collect();
    let (status, answer) = call(
        &team.server,
        "PUT",
        "/v1/items",
        &board,
        &json!({"source": "board", "items": items}),
    );
    assert_eq!(status, 200, "{answer}");
    let expected: Vec<String> = (1..=150).map(|n| format!("gh:acme/widgets#{n}")).collect();

    let refs = |page: &Value, list: &str| -> Vec<String> {
        page[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["item"]["ref"].as_str().unwrap().to_owned())
            .collect()
    };
    let (code, first) = team.alice.json(&work, &["ready"]);
    assert_eq!(code, Some(0), "{first}");
    assert_eq!(refs(&first, "ready"), expected[..20]);
    let cursor = first["next"].as_str().unwrap().to_owned();
    let (_, second) = team.alice.json(&work, &["ready", "--cursor", &cursor]);
    assert_eq!(refs(&second, "ready"), expected[20..40]);

    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut args = vec!["ready", "--limit", "100"];
        if let Some(cursor) = &cursor {
            args.extend(["--cursor", cursor.as_str()]);
        }
        let (code, page) = team.alice.json(&work, &args);
        assert_eq!(code, Some(0), "{page}");
        assert!(bytes(&page) <= LIST_LIMIT, "ready: {} bytes", bytes(&page));
        seen.extend(refs(&page, "ready"));
        match page["next"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(seen, expected, "every ready item once, in order");

    let mut listed = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut args = vec!["items", "--limit", "100"];
        if let Some(cursor) = &cursor {
            args.extend(["--cursor", cursor.as_str()]);
        }
        let (code, page) = team.alice.json(&work, &args);
        assert_eq!(code, Some(0), "{page}");
        assert!(bytes(&page) <= LIST_LIMIT, "items: {} bytes", bytes(&page));
        listed.extend(
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["ref"].as_str().unwrap().to_owned()),
        );
        match page["next"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(listed, expected, "every item once, in queue order");
}
