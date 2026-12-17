//! `yw run` against a real server, with scripts in place of Claude Code and `gh` that can end the
//! run's process in each state, as a crash or a closed laptop would.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;
use yw_test_server::two_repositories;

use crate::support::{API_REMOTE, Setup, git, text};

/// Claude Code as far as a run uses it: the implementer writes the fix, the reviewer approves.
/// A file `crash-implement` or `crash-review` beside it ends the run's process instead, once; a file
/// `hang-implement` has the implementer write the fix and then work on until it is ended.
const CLAUDE: &str = r#"#!/bin/sh
here=$(cd "$(dirname "$0")" && pwd)
cat > /dev/null
case " $* " in *" --json-schema "*) what=review ;; *) what=implement ;; esac
n=$(( $(cat "$here/$what-count" 2>/dev/null || echo 0) + 1 ))
echo $n > "$here/$what-count"
if [ -f "$here/crash-$what" ]; then rm "$here/crash-$what"; kill -9 $PPID; exit 1; fi
if [ $what = implement ]; then
  echo 'fn refund() { skip_zero() }' > refund.rs
  if [ -f "$here/hang-implement" ]; then echo $$ > "$here/agent"; sleep 300; exit 0; fi
  echo '{"type":"result","subtype":"success","is_error":false,"session_id":"s-1","total_cost_usd":0.01,"result":"Skipped refunds of zero.","terminal_reason":"completed"}'
else
  echo '{"type":"result","subtype":"success","is_error":false,"session_id":"s-2","total_cost_usd":0.005,"result":"","structured_output":{"verdict":"approve","findings":[]},"terminal_reason":"completed"}'
fi
"#;

/// `gh` as far as a run uses it, keeping a pull request for each head. A file `crash-create` beside
/// it ends the run's process right after it opened one, once; `state` holds what `pr view` says.
const GH: &str = r#"#!/bin/sh
here=$(cd "$(dirname "$0")" && pwd)
what="$1 $2"
head=
for argument in "$@"; do
  [ "$previous" = --head ] && head=$argument
  previous=$argument
done
mkdir -p "$here/prs"
file="$here/prs/$(echo "$head" | tr / _)"
case "$what" in
"pr list")
  if [ -f "$file" ]; then echo "[{\"url\":\"https://github.com/acme/api/pull/$(cat "$file")\"}]"; else echo '[]'; fi ;;
"pr create")
  n=$(( $(ls "$here/prs" | wc -l) + 7 ))
  echo $n > "$file"
  echo create >> "$here/creates"
  if [ -f "$here/crash-create" ]; then rm "$here/crash-create"; kill -9 $PPID; exit 1; fi
  echo "https://github.com/acme/api/pull/$n" ;;
"pr view") echo "{\"state\":\"$(cat "$here/state" 2>/dev/null || echo OPEN)\"}" ;;
*) exit 2 ;;
esac
"#;

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("not JSON: {}", text(&output.stdout)))
}

fn write(dir: &Path, path: &str, content: &str) {
    let file = dir.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

struct Lab {
    setup: Setup,
    api: PathBuf,
    bin: PathBuf,
}

impl Lab {
    /// A checkout of `acme/api` whose pushes go to a local remote, with `refund.rs` to fix, and
    /// `run.toml` checking for the fix unless `checked` is false.
    fn new(checked: bool) -> Self {
        let setup = Setup::new();
        let api = setup.api();
        write(&api, "refund.rs", "fn refund() { charge() }\n");
        git(&api, &["add", "-A"]);
        git(&api, &["commit", "-q", "-m", "refund"]);
        let remote = setup.root.path().join("remote.git");
        git(
            setup.root.path(),
            &["init", "-q", "--bare", remote.to_str().unwrap()],
        );
        let rewrite = format!("url.{}.pushInsteadOf", remote.display());
        git(&api, &["config", &rewrite, API_REMOTE]);
        let bin = setup.root.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        for (name, script) in [("claude", CLAUDE), ("gh", GH)] {
            fs::write(bin.join(name), script).unwrap();
            Command::new("chmod")
                .arg("+x")
                .arg(bin.join(name))
                .status()
                .unwrap();
        }
        if checked {
            let crash = bin.join("crash-check");
            write(
                &api,
                ".git/yw/run.toml",
                &format!(
                    "[run]\nbase = \"main\"\n[[run.checks]]\nname = \"tests\"\ncommand = \"if [ -f {0} ]; then rm {0}; kill -9 $PPID; fi; grep -q skip_zero refund.rs\"\n",
                    crash.display()
                ),
            );
        }
        Self { setup, api, bin }
    }

    fn yw(&self, args: &[&str]) -> Output {
        self.process(args).output().unwrap()
    }

    /// `yw` as the test's person, with the scripts first on its path.
    fn process(&self, args: &[&str]) -> Command {
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut command = self.setup.process("alice", &self.api);
        command.env("PATH", path).args(args);
        command
    }

    fn item(&self, number: u32, title: &str) -> String {
        let reference = format!("gh:acme/api#{number}");
        let created = self.yw(&["new", &reference, "--title", title]);
        assert!(created.status.success(), "{}", text(&created.stderr));
        reference
    }

    fn item_json(&self, reference: &str) -> Value {
        json(&self.yw(&["item", reference, "--json"]))
    }

    /// The run's key, from the first line `yw run` printed.
    fn key(output: &Output) -> String {
        Self::key_in(&text(&output.stdout))
    }

    fn key_in(line: &str) -> String {
        line.split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    }

    /// Whether the process whose id the agent wrote down still runs.
    fn agent_runs(&self) -> bool {
        let id = fs::read_to_string(self.bin.join("agent")).unwrap();
        Command::new("kill")
            .args(["-0", id.trim()])
            .status()
            .unwrap()
            .success()
    }

    fn calls(&self, what: &str) -> u32 {
        fs::read_to_string(self.bin.join(format!("{what}-count")))
            .map(|count| count.trim().parse().unwrap_or(0))
            .unwrap_or(0)
    }

    fn creates(&self) -> usize {
        fs::read_to_string(self.bin.join("creates"))
            .unwrap_or_default()
            .lines()
            .count()
    }
}

#[test]
fn a_run_takes_an_item_to_a_pull_request_and_its_merge_completes_the_item() {
    let lab = Lab::new(true);
    let item = lab.item(7, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let out = text(&ran.stdout);
    let key = Lab::key(&ran);
    assert!(out.contains("waits for you on acme/api#7"), "{out}");

    let id = lab.item_json(&item)["item"]["id"].to_string();
    let pushed = git(
        &lab.setup.root.path().join("remote.git"),
        &["for-each-ref", "--format=%(refname:short) %(subject)"],
    );
    assert_eq!(
        pushed.trim(),
        format!("alice/{id}-skip-refunds-of-zero Skip refunds of zero")
    );
    let claim = &lab.item_json(&item)["claim"];
    assert_eq!(claim["review"]["prs"][0], "acme/api#7", "{claim}");
    assert!(!lab.setup.root.path().join("api-runs").join(&key).exists());

    fs::write(lab.bin.join("state"), "MERGED").unwrap();
    let settled = lab.yw(&["run", "status"]);
    assert!(settled.status.success(), "{}", text(&settled.stderr));
    assert!(text(&settled.stdout).contains("merged as acme/api#7"));
    fs::write(lab.bin.join("state"), "OPEN").unwrap();
    assert!(
        text(&lab.yw(&["run", "status"]).stdout).contains("merged as acme/api#7"),
        "a merged run is read again"
    );
    let done = lab.item_json(&item);
    assert_eq!(done["item"]["status"], "done", "{done}");
    assert!(
        text(&lab.yw(&["run", "log", &key]).stdout).contains("merged; #"),
        "the log says nothing of the merge"
    );
}

#[test]
fn a_run_ended_in_any_state_goes_on_where_it_stopped_and_opens_one_pull_request() {
    let lab = Lab::new(true);
    for (number, crash) in [
        (8, "implement"),
        (9, "check"),
        (10, "review"),
        (11, "create"),
    ] {
        let item = lab.item(number, &format!("Skip refunds of zero, {crash}"));
        fs::write(lab.bin.join(format!("crash-{crash}")), "").unwrap();
        let ended = lab.yw(&["run", &item]);
        assert!(!ended.status.success(), "{crash}: {}", text(&ended.stdout));
        let key = Lab::key(&ended);

        let resumed = lab.yw(&["run", "resume", &key]);
        assert!(
            resumed.status.success(),
            "{crash}: {}",
            text(&resumed.stderr)
        );
        assert!(
            text(&resumed.stdout).contains("waits for you on acme/api#"),
            "{crash}: {}",
            text(&resumed.stdout)
        );
        let again = lab.yw(&["run", "resume", &key]);
        assert!(
            text(&again.stdout).contains("nothing to go on with"),
            "{crash}"
        );
    }
    assert_eq!(lab.creates(), 4);
    // Each agent worked once for each run, and once more for the run its own end cut short.
    assert_eq!(lab.calls("implement"), 5);
    assert_eq!(lab.calls("review"), 5);
}

#[test]
fn a_run_whose_branch_the_member_may_not_push_claims_nothing() {
    let lab = Lab::new(true);
    let mut settings = two_repositories();
    settings["repos"][0]["protected_refs"] =
        serde_json::json!([{"ref": "refs/heads/alice/*", "pushers": ["bob"]}]);
    lab.setup
        .server
        .settings(&lab.setup.alice, settings)
        .unwrap();
    // The push is judged by the address the project knows the repository by.
    let remote = lab.setup.root.path().join("remote.git");
    let rewrite = format!("url.{}.pushInsteadOf", remote.display());
    git(&lab.api, &["config", "--unset", &rewrite]);
    let item = lab.item(13, "Skip refunds of zero");
    let refused = lab.yw(&["run", &item]);
    let out = text(&refused.stdout);
    assert!(out.contains("failed: its branch cannot be pushed"), "{out}");
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 0);
}

#[test]
fn a_repository_without_checks_runs_nothing() {
    let lab = Lab::new(false);
    let item = lab.item(12, "Skip refunds of zero");
    let refused = lab.yw(&["run", &item]);
    assert!(!refused.status.success());
    assert!(
        text(&refused.stderr).contains("run.toml does not exist"),
        "{}",
        text(&refused.stderr)
    );
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
}

#[test]
fn a_stopped_run_ends_its_agent_keeps_its_work_and_releases_its_claim() {
    let lab = Lab::new(true);
    let item = lab.item(14, "Skip refunds of zero");
    fs::write(lab.bin.join("hang-implement"), "").unwrap();
    let mut running = lab
        .process(&["run", &item])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(running.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    let key = Lab::key_in(&first);
    let waited = Instant::now();
    while !lab.bin.join("agent").exists() && waited.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(50));
    }

    let again = lab.yw(&["run", "resume", &key]);
    assert!(
        text(&again.stderr).contains(&format!("Run {key} is at work in process {}", running.id())),
        "{}",
        text(&again.stderr)
    );
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(
        text(&stopped.stdout).contains("stopped"),
        "{}",
        text(&stopped.stdout)
    );
    running.wait().unwrap();

    assert!(!lab.agent_runs());
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    let id = lab.item_json(&item)["item"]["id"].to_string();
    let branch = format!("alice/{id}-skip-refunds-of-zero");
    assert_eq!(
        git(&lab.api, &["log", "-1", "--format=%s", &branch]).trim(),
        "Work left when the run ended"
    );
    assert!(git(&lab.api, &["show", &format!("{branch}:refund.rs")]).contains("skip_zero"));
    assert!(!lab.setup.root.path().join("api-runs").join(&key).exists());
}

#[test]
fn a_run_no_process_is_at_is_stopped_where_it_stands() {
    let lab = Lab::new(true);
    let item = lab.item(15, "Skip refunds of zero");
    fs::write(lab.bin.join("crash-implement"), "").unwrap();
    let ended = lab.yw(&["run", &item]);
    let key = Lab::key(&ended);
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(
        text(&stopped.stdout).contains("stopped"),
        "{}",
        text(&stopped.stdout)
    );
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert!(!lab.setup.root.path().join("api-runs").join(&key).exists());
    assert!(text(&lab.yw(&["run", "resume", &key]).stdout).contains("nothing to go on with"));
}
