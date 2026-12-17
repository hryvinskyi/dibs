//! Every interpreter that is known to take a script without a name, as far as it is installed here.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use yw_secret::model::{Delivery, Ended};

use super::bench::{Ask, Bench, text};
use super::support::{is_busy, start_written};

/// A language: the lines of a script, the last of which says `last` and its first two arguments.
struct Language {
    first_line: &'static str,
    comment: &'static str,
    last_line: &'static str,
}

const SHELL: Language = Language {
    first_line: "",
    comment: "#",
    last_line: "echo \"last $1 $2\"",
};

const PLACES: [&str; 4] = ["/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"];

/// The interpreters, and whether each is on every machine.
const KNOWN: [(&str, bool, Language); 10] = [
    ("sh", true, SHELL),
    ("bash", true, SHELL),
    ("dash", false, SHELL),
    ("zsh", false, SHELL),
    (
        "perl",
        false,
        Language {
            first_line: "",
            comment: "#",
            last_line: "print \"last $ARGV[0] $ARGV[1]\\n\";",
        },
    ),
    (
        "ruby",
        false,
        Language {
            first_line: "",
            comment: "#",
            last_line: "puts \"last #{ARGV[0]} #{ARGV[1]}\"",
        },
    ),
    (
        "expect",
        false,
        Language {
            first_line: "",
            comment: "#",
            last_line: "puts \"last [lindex $argv 0] [lindex $argv 1]\"",
        },
    ),
    (
        "node",
        false,
        Language {
            first_line: "",
            comment: "//",
            last_line: "console.log(`last ${process.argv[2]} ${process.argv[3]}`)",
        },
    ),
    (
        "php",
        false,
        Language {
            first_line: "<?php",
            comment: "//",
            last_line: "echo \"last $argv[1] $argv[2]\\n\";",
        },
    ),
    (
        "python3",
        false,
        Language {
            first_line: "",
            comment: "#",
            last_line: "import sys; print('last', sys.argv[1], sys.argv[2])",
        },
    ),
];

/// Why the interpreter at `path` cannot be tried here, when it cannot. One that this user could
/// change is started from a copy, and some find their libraries only from where they stand.
fn no_use_of(bench: &Bench, path: &Path) -> Option<&'static str> {
    if cfg!(target_os = "linux") && path.ends_with("node") {
        return Some("looks for the name behind the descriptor on this system");
    }
    let copy = bench.program("copy", fs::read(path).ok()?);
    let starts = ends_well(Command::new(copy).arg("--version"));
    let of_the_system = path.starts_with("/bin") || path.starts_with("/usr/bin");
    (!starts && !of_the_system).then_some("does not start from a copy")
}

/// Whether `command` ends with success. One the system never lets begin is stopped.
fn ends_well(command: &mut Command) -> bool {
    let quiet = command.stdin(Stdio::null()).stdout(Stdio::null());
    let quiet = quiet.stderr(Stdio::null());
    let Ok(mut child) = start_written(|| quiet.spawn(), is_busy) else {
        return false;
    };
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        if let Ok(Some(status)) = child.try_wait() {
            return status.success();
        }
        thread::sleep(Duration::from_millis(5));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    false
}

#[test]
fn each_known_interpreter_runs_a_script_to_its_last_line() {
    let mut tried = 0;
    for (name, everywhere, language) in KNOWN {
        let found: Vec<_> = PLACES
            .iter()
            .map(|place| Path::new(place).join(name))
            .filter(|path| path.exists())
            .collect();
        assert!(!everywhere || !found.is_empty(), "{name} is missing");
        if found.is_empty() {
            println!("skipped: {name} is not installed");
        }
        for path in found {
            let bench = Bench::new();
            if let Some(why) = no_use_of(&bench, &path) {
                println!("skipped: {} {why}", path.display());
                assert!(!everywhere, "{name} {why}");
                continue;
            }
            // Longer than a pipe or a buffer holds.
            let line = format!("{} {}\n", language.comment, "x".repeat(70));
            let script = format!(
                "#!{}\n{}\n{}{}\n",
                path.display(),
                language.first_line,
                line.repeat(2000),
                language.last_line
            );
            bench.program("script", script);
            let outcome = bench.run(
                &Ask::new("./script", &["one", "two words"]),
                Delivery::Descriptor,
            );
            let (output, errors) = (&outcome.output.stdout, &outcome.output.stderr);
            let last = text(output).lines().last();
            assert_eq!(
                last,
                Some("last one two words"),
                "{}: {:?} {}",
                path.display(),
                outcome.ended,
                text(errors)
            );
            assert_eq!(outcome.ended, Ended::Status(0), "{}", path.display());
            println!("ran: {}", path.display());
            tried += 1;
        }
    }
    assert!(tried >= 2);
}
