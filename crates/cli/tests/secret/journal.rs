//! The journal, whole and for one work item.

use std::fs;

use serde_json::json;

use crate::machine::{Machine, SECRET, finish};

const ITEM: &str = "acme/widgets#42";

/// The only file below `directory`.
fn only_file(directory: &std::path::Path) -> std::path::PathBuf {
    let files: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    let [file] = files.as_slice() else {
        panic!("one file, not {files:?}");
    };
    file.clone()
}

#[test]
fn the_log_and_the_summary_of_an_item_say_what_happened_and_that_a_changed_journal_was_changed() {
    let machine = Machine::new();
    machine.program("tool", "#!/bin/sh\n");
    let _serving = machine.serve_with_the_secret();
    let ran = finish(machine.run(&["--item", ITEM], "./tool"));
    assert!(ran.status.success(), "{ran:?}");
    let of_item = ["log", "--summary", "--item", ITEM];

    let log = machine.said(&["log"]);
    assert_eq!(log.status, 0, "{log:?}");
    let first = log.out.lines().next().unwrap();
    assert!(
        first.contains("secret set") && first.contains(SECRET),
        "{log:?}"
    );
    assert!(
        log.out.lines().last().unwrap().contains("status 0"),
        "{log:?}"
    );
    let data = machine.data(&["log"]);
    assert_eq!(data["chain"], "holds");
    assert_eq!(
        data["entries"].as_array().unwrap().len(),
        log.out.lines().count()
    );

    let summary = machine.said(&of_item);
    assert_eq!(summary.status, 0, "{summary:?}");
    assert!(summary.out.contains("journal: holds"), "{summary:?}");
    assert!(summary.out.contains("asked: 1"), "{summary:?}");
    for kept_out in [SECRET, "tool", ITEM, "to deploy"] {
        assert!(!summary.out.contains(kept_out), "{kept_out}: {summary:?}");
    }
    let key = &machine.data(&["rules", "list"])["rules"][0]["key"];
    let data = machine.data(&of_item);
    assert_eq!(
        data,
        json!({
            "counts": {"asked": 1, "approved": 1, "rule_saved": 1, "starting": 1, "ended": 1},
            "keys": [key],
            "chain": "holds",
        })
    );

    let places = yw_secret_host::Places::under(&machine.home);
    let file = only_file(&places.directory().join("journal"));
    let journal = fs::read_to_string(&file).unwrap();
    fs::write(&file, journal.replacen("secret_set", "secret_sat", 1)).unwrap();

    for command in [&["log"][..], &of_item] {
        let said = machine.said(command);
        assert_eq!(said.status, 1, "{said:?}");
        assert!(said.err.contains("line 1 "), "{said:?}");
    }
    assert_eq!(
        machine.data(&["log"])["chain"],
        json!({"broken": {"line": 1}})
    );
}
