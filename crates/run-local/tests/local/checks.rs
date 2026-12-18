//! The project's checks run on a tree, with real commands.

use std::ffi::OsString;
use std::time::Duration;

use tempfile::TempDir;

use yw_run::{Check, RunKey};
use yw_run_local::{CheckCommand, Checked, CheckedOutcome, Checker, Environment, Place};

fn check(name: &str, command: &str) -> CheckCommand {
    CheckCommand {
        name: name.to_owned(),
        command: command.to_owned(),
    }
}

/// Runs `commands` in a new tree, and answers what they did and the tree.
fn run(commands: &[CheckCommand], time: Duration) -> (Checked, TempDir) {
    let tree = TempDir::new().unwrap();
    let records = TempDir::new().unwrap();
    let own = |name: &str| match name {
        "PATH" => std::env::var_os("PATH"),
        other => Some(OsString::from(format!("the person's {other}"))),
    };
    let run = RunKey::parse("r-1").unwrap();
    let checked = Checker::new(Environment::new(&own, &[]), Duration::from_millis(300)).run(
        commands,
        Place {
            run: &run,
            tree: tree.path(),
            records: records.path(),
        },
        time,
    );
    (checked, tree)
}

fn ran((checked, _tree): (Checked, TempDir)) -> Vec<Check> {
    match checked.outcome {
        CheckedOutcome::Ran(checks) => checks.all().to_vec(),
        other => panic!("the checks did not run: {other:?}"),
    }
}

#[test]
fn every_check_runs_and_says_how_it_ended() {
    let checks = ran(run(
        &[
            check("lint", "echo 'line 3 is too long' >&2; exit 1"),
            check("tests", "seq 1 100"),
            check(
                "env",
                "printenv YW_RUN; printenv CARGO_MANIFEST_DIR || echo none",
            ),
        ],
        Duration::from_secs(60),
    ));
    let [lint, tests, env] = checks.as_slice() else {
        panic!("not three checks: {checks:?}");
    };
    assert!(!lint.passed);
    assert_eq!(lint.output, "line 3 is too long");
    assert!(tests.passed);
    let kept: Vec<&str> = tests.output.lines().collect();
    assert_eq!(kept.len(), 60);
    assert_eq!(kept.first(), Some(&"41"));
    // Cargo sets the second for every test it runs, so it is there to leak.
    assert_eq!(env.output, "r-1\nnone");
}

#[test]
fn the_checks_share_one_time_and_none_starts_after_it_is_up() {
    let (checked, _tree) = run(
        &[check("first", "sleep 1"), check("second", "sleep 1")],
        Duration::from_millis(1500),
    );
    // Each check alone ends within the time; together they do not.
    assert!(matches!(checked.outcome, CheckedOutcome::OutOfTime));

    let (checked, tree) = run(
        &[check("first", "sleep 5"), check("second", "touch started")],
        Duration::from_millis(500),
    );
    assert!(matches!(checked.outcome, CheckedOutcome::OutOfTime));
    assert!(!tree.path().join("started").exists());
}
