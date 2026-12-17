//! What a check says, and the rules it goes by.

use std::fs;
use std::os::unix::fs::symlink;
use std::sync::Arc;

use serde_json::json;
use yw_secret::model::{Output, Scope};

use crate::machine::{Machine, allowing, finish};

const CHECK: [&str; 3] = ["check", "--env", "TOKEN=deploy-token"];

#[test]
fn a_check_says_what_a_run_would_meet_before_and_after_its_rule() {
    let machine = Machine::new();
    machine.program("tool", "#!/bin/sh\necho x >>started\n");
    let _serving = machine.serve_with_the_secret();
    let check = |program| machine.said(&[&CHECK[..], &["--", program]].concat());
    let checked = |program| {
        let check = [&CHECK[..], &["--json", "--", program]].concat();
        machine.said(&check).json()
    };

    let asks = check("./tool");
    assert_eq!(asks.status, 0, "{asks:?}");
    assert!(asks.out.contains("would be asked"), "{asks:?}");
    assert!(!machine.folder.join("started").exists());
    assert!(finish(machine.run(&[], "./tool")).status.success());

    let listed = machine.data(&["rules", "list"]);
    let key = listed["rules"][0]["key"].as_str().unwrap().to_owned();
    let covered = check("./tool");
    assert_eq!(covered.status, 0, "{covered:?}");
    assert!(covered.out.contains(&key), "{covered:?}");
    let verdict = json!({"verdict": "runs_unasked", "key": key});
    assert_eq!(checked("./tool"), verdict);

    let none = check("./nothing");
    assert_eq!((none.status, none.out.as_str()), (1, ""), "{none:?}");
    assert!(none.err.contains("does not exist"), "{none:?}");
    let none = checked("./nothing");
    assert_eq!(none["verdict"], "cannot_run");
    assert_eq!(none["error"]["code"], "cannot_bind");

    let shown = machine.said(&["rules", "list"]);
    assert!(shown.out.contains(&key), "{shown:?}");
    let program = machine.folder.join("tool");
    assert!(shown.out.contains(program.to_str().unwrap()), "{shown:?}");
    let revoked = machine.said(&["rules", "revoke", &key]);
    assert_eq!(revoked.status, 0, "{revoked:?}");
    assert!(revoked.out.contains(&key), "{revoked:?}");
    assert_eq!(checked("./tool"), json!({"verdict": "would_ask"}));
    let gone = machine.said(&["rules", "revoke", &key]);
    assert_eq!(gone.status, 1, "{gone:?}");
    let started = fs::read_to_string(machine.folder.join("started")).unwrap();
    assert_eq!(started, "x\n", "only the run started the program");
}

/// A rule keeps real paths: one named through a link would put every run to the person again.
#[test]
fn a_bound_file_is_the_same_by_any_of_its_paths() {
    let mut machine = Machine::new();
    let window = Arc::new(allowing(Scope::Always, Output::Returned));
    machine.ports.approver = window.clone();
    machine.program("tool", "#!/bin/sh\n");
    fs::write(machine.folder.join("settings"), "a").unwrap();
    symlink("settings", machine.folder.join("link")).unwrap();
    let _serving = machine.serve_with_the_secret();

    for path in ["link", "./settings", "link"] {
        let ran = finish(machine.run(&["--bind", path], "./tool"));
        assert!(ran.status.success(), "{path}: {ran:?}");
    }

    let seen = window.seen();
    assert_eq!(seen.len(), 1);
    let bound = seen[0].bound.bound().first().unwrap();
    assert_eq!(bound.real_path.as_path(), machine.folder.join("settings"));
}
