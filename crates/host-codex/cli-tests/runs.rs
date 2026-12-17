//! `yw run` against a real server, with a script in place of Codex.

use std::fs;

use serde_json::Value;

#[path = "../../cli/tests/runs/lab.rs"]
mod lab;

use lab::{Lab, Program, git, text};

/// Codex as far as a run uses it: `codex exec`, its prompt read from standard input, the events
/// printed a line each. Its session start runs yw's hook unless a file `no-hooks` is beside it, as
/// Codex skips hooks nobody approved. The implementer writes the fix; the reviewer reads the form
/// of its answer from the file it is given and approves.
const CODEX: &str = include_str!("codex.sh");

const PROGRAM: Program<'static> = Program {
    name: "codex",
    command: "codex",
    script: CODEX,
};

#[test]
fn codex_takes_an_item_to_a_pull_request_with_its_cost_unknown() {
    let lab = Lab::new(&[PROGRAM], true);
    let item = lab.item(7, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let out = text(&ran.stdout);
    assert!(out.contains("waits for you on acme/api#7"), "{out}");
    assert!(out.contains("cost unknown"), "{out}");
    // The only program installed reviews its own work, in a session of its own.
    assert_eq!(lab.calls_of("codex"), "implement\nreview\n");
    assert_eq!(lab.creates(), 1);
    assert!(
        git(
            &lab.api,
            &["show", &format!("{}:refund.rs", lab.branch(&item))]
        )
        .contains("skip_zero")
    );
}

#[test]
fn codex_without_yws_hooks_ends_the_run_saying_how_to_approve_them() {
    let lab = Lab::new(&[PROGRAM], true);
    fs::write(lab.bin.join("no-hooks"), "").unwrap();
    let item = lab.item(8, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let key = Lab::key(&ran);
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert!(log.contains("approve yw's hooks in /hooks"), "{log}");
    assert_eq!(lab.calls("review"), 0);
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
}
