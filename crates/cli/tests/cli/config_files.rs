//! A checkout governed by the configuration file under its older name: the program reads it and
//! leaves it as it was; beside a file under the new name in the same directory it is ignored, and
//! the program says so once per command, or, in a hook, in the brief at a session's start alone.

use std::fs;
use std::path::Path;

use serde_json::json;

use crate::support::{API_REMOTE, Setup, json, status, text};

const OLDER: &str = ".dibs.toml";

/// `yw hook neutral <event>` as alice in `cwd`, for a session, with the event's `tool`.
fn hook(
    setup: &Setup,
    cwd: &Path,
    event: &str,
    tool: Option<serde_json::Value>,
) -> serde_json::Value {
    let mut input = json!({
        "protocol": 1,
        "session": "sess-1234-abcd",
        "cwd": cwd.to_string_lossy(),
        "thread": "main",
    });
    if let Some(tool) = tool {
        input["tool"] = tool;
    }
    let out = setup
        .yw(&setup.alice, cwd)
        .args(["hook", "neutral", event])
        .write_stdin(input.to_string())
        .output()
        .unwrap();
    assert_eq!(status(&out), 0);
    json(&out)
}

#[test]
fn a_checkout_with_only_the_older_file_is_governed_by_it_and_the_file_is_left_as_it_was() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    fs::rename(api.join(".yw.toml"), api.join(OLDER)).unwrap();
    let before = fs::read(api.join(OLDER)).unwrap();

    let out = setup
        .yw(&setup.alice, &api)
        .args(["check", "README.md"])
        .output()
        .unwrap();
    assert_eq!(status(&out), 0, "a command that needs a checkout finds one");
    assert!(
        !text(&out.stderr).contains("ignored"),
        "{}",
        text(&out.stderr)
    );

    assert_eq!(fs::read(api.join(OLDER)).unwrap(), before, "byte for byte");
    assert!(!api.join(".yw.toml").exists(), "no new file is made");
}

#[test]
fn beside_the_new_file_the_older_one_is_ignored_and_the_program_says_so() {
    let setup = Setup::new();
    let api = setup.checkout("api", Some("api"), API_REMOTE);
    fs::write(api.join(OLDER), "this is not what governs").unwrap();

    let out = setup
        .yw(&setup.alice, &api)
        .args(["check", "README.md"])
        .output()
        .unwrap();
    assert_eq!(status(&out), 0, "the new file governs");
    let said = text(&out.stderr);
    assert_eq!(said.matches(OLDER).count(), 1, "said once: {said}");
    assert!(said.contains("ignored"), "{said}");

    let started = hook(&setup, &api, "session-started", None);
    let notice = started["notice"].as_str().unwrap_or_default();
    assert!(notice.contains(OLDER), "the brief says it: {started}");

    let edited = hook(
        &setup,
        &api,
        "before-tool",
        Some(json!({"kind": "edit", "paths": ["README.md"]})),
    );
    assert!(
        !edited.to_string().contains(OLDER),
        "an edit check says nothing of it: {edited}"
    );
}
