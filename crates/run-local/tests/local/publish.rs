//! A run's work published with real git, and a script in place of `gh`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use yw_domain::review::PrRef;
use yw_run::{Forge, ForgeError, PrState, Workplace};
use yw_run_local::{GhForge, Publication, PublishError, Publisher, TreeError};

use crate::trees::{Bench, branch, git, key};

/// `gh` as far as publishing uses it, keeping its one pull request, and the text it was opened
/// with, in files beside it. A file
/// `refuse` makes it refuse to open one; `lose` makes it open one and then fail, as a connection
/// lost before the answer came would.
pub(crate) const GH: &str = r#"#!/bin/sh
here=$(cd "$(dirname "$0")" && pwd)
what="$1 $2"
head=
for argument in "$@"; do
  [ "$previous" = --head ] && head=$argument
  [ "$previous" = --body ] && body=$argument
  previous=$argument
done
echo "$*" | head -c 60 >> "$here/calls"; echo >> "$here/calls"
case "$what" in
"pr list")
  if [ -f "$here/open" ] && [ "$(cat "$here/open")" = "$head" ]; then
    echo '[{"url":"https://github.com/Acme/Widgets/pull/7"}]'
  else
    echo '[]'
  fi ;;
"pr create")
  if [ -f "$here/refuse" ]; then echo 'GraphQL: No commits between main and the head' >&2; exit 1; fi
  echo "$head" > "$here/open"
  printf '%s' "$body" > "$here/body"
  if [ -f "$here/lose" ]; then echo 'connection reset by peer' >&2; exit 1; fi
  echo 'https://github.com/Acme/Widgets/pull/7' ;;
"pr view") echo "{\"state\":\"$(cat "$here/state")\"}" ;;
*) exit 2 ;;
esac
"#;

struct Publishing {
    bench: Bench,
    gh: PathBuf,
    place: Workplace,
}

impl Publishing {
    /// A run's tree with a change in it, and a `gh` in a directory of its own.
    fn new() -> Self {
        let bench = Bench::new();
        let tools = bench.dir.path().join("tools");
        fs::create_dir(&tools).unwrap();
        let gh = tools.join("gh");
        fs::write(&gh, GH).unwrap();
        Command::new("chmod").arg("+x").arg(&gh).status().unwrap();
        let place = bench
            .trees
            .make(&key("r-1"), &branch(), "origin/main")
            .unwrap();
        fs::write(
            place.tree.join("refund.rs"),
            "fn refund() { skip_zero() }\n",
        )
        .unwrap();
        Self { bench, gh, place }
    }

    fn forge(&self) -> GhForge {
        GhForge::new(&self.gh, &self.bench.checkout)
    }

    fn publish(&self) -> Result<Publication, PublishError> {
        Publisher::new(&self.bench.trees, &self.forge()).publish(
            &self.place,
            "origin/main",
            "Skip refunds of zero",
            "Refunds of zero are skipped.",
        )
    }

    fn tool_file(&self, name: &str) -> PathBuf {
        self.gh.with_file_name(name)
    }

    fn creates(&self) -> usize {
        fs::read_to_string(self.tool_file("calls"))
            .unwrap_or_default()
            .lines()
            .filter(|call| call.starts_with("pr create"))
            .count()
    }

    /// A commit on the remote's `main` that writes `text` to `file`.
    fn base_moves(&self, file: &str, text: &str) -> String {
        fs::write(self.bench.remote.join(file), text).unwrap();
        git(&self.bench.remote, &["add", "."]);
        git(&self.bench.remote, &["commit", "-q", "-m", "Elsewhere"]);
        git(&self.bench.remote, &["rev-parse", "HEAD"])
    }
}

fn opened() -> Publication {
    Publication::Opened(PrRef::parse("acme/widgets#7").unwrap())
}

#[test]
fn the_work_is_pushed_with_one_pull_request_however_often_it_is_published() {
    let publishing = Publishing::new();
    assert_eq!(publishing.publish().unwrap(), opened());
    let head = git(&publishing.place.tree, &["rev-parse", "HEAD"]);
    assert_eq!(
        git(
            &publishing.bench.remote,
            &["rev-parse", "refs/heads/alice/42-refund"]
        ),
        head
    );
    assert_eq!(
        git(&publishing.place.tree, &["log", "-1", "--format=%s"]),
        "Skip refunds of zero"
    );

    assert_eq!(publishing.publish().unwrap(), opened());
    assert_eq!(publishing.creates(), 1);
}

#[test]
fn a_pull_request_whose_answer_was_lost_is_found_and_a_refused_one_is_an_error() {
    let publishing = Publishing::new();
    fs::write(publishing.tool_file("lose"), "").unwrap();
    assert_eq!(publishing.publish().unwrap(), opened());

    let refused = Publishing::new();
    fs::write(refused.tool_file("refuse"), "").unwrap();
    let error = refused.publish().unwrap_err();
    assert!(
        matches!(&error, PublishError::Forge(ForgeError::Refused { said, .. }) if said.contains("No commits")),
        "{error:?}"
    );
}

#[test]
fn work_moved_onto_a_newer_base_is_checked_again_before_it_is_published() {
    let publishing = Publishing::new();
    let newer = publishing.base_moves("other.rs", "fn other() {}\n");
    assert_eq!(
        publishing.publish().unwrap(),
        Publication::Rebased(yw_domain::commit::CommitSha::parse(&newer).unwrap())
    );
    assert_eq!(git(&publishing.place.tree, &["rev-parse", "HEAD~1"]), newer);
    assert_eq!(publishing.creates(), 0);
    assert_eq!(publishing.publish().unwrap(), opened());
}

#[test]
fn a_push_replaces_the_runs_own_earlier_one_and_nobody_elses() {
    let publishing = Publishing::new();
    assert_eq!(publishing.publish().unwrap(), opened());
    publishing.base_moves("other.rs", "fn other() {}\n");
    assert!(matches!(
        publishing.publish().unwrap(),
        Publication::Rebased(_)
    ));
    assert_eq!(publishing.publish().unwrap(), opened());
    let ours = git(&publishing.place.tree, &["rev-parse", "HEAD"]);

    let person = publishing.bench.dir.path().join("person");
    git(
        publishing.bench.dir.path(),
        &[
            "clone",
            "-q",
            "--branch",
            "alice/42-refund",
            publishing.bench.remote.to_str().unwrap(),
            "person",
        ],
    );
    git(
        &person,
        &[
            "-c",
            "user.name=Bob",
            "-c",
            "user.email=bob@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "Bob's",
        ],
    );
    git(&person, &["push", "-q", "origin", "alice/42-refund"]);
    let bobs = git(&person, &["rev-parse", "HEAD"]);

    fs::write(publishing.place.tree.join("refund.rs"), "fn refund() {}\n").unwrap();
    assert!(matches!(
        publishing.publish(),
        Err(PublishError::Tree(TreeError::Refused { .. }))
    ));
    assert_ne!(bobs, ours);
    assert_eq!(
        git(
            &publishing.bench.remote,
            &["rev-parse", "refs/heads/alice/42-refund"]
        ),
        bobs
    );
}

#[test]
fn work_that_conflicts_with_the_base_is_left_as_it_was() {
    let publishing = Publishing::new();
    publishing.base_moves("refund.rs", "fn refund() { charge_twice() }\n");
    let error = publishing.publish().unwrap_err();
    assert!(
        matches!(&error, PublishError::Tree(TreeError::Conflict(files)) if files == &["refund.rs"]),
        "{error:?}"
    );
    assert_eq!(git(&publishing.place.tree, &["status", "--porcelain"]), "");
    assert_eq!(
        fs::read_to_string(publishing.place.tree.join("refund.rs")).unwrap(),
        "fn refund() { skip_zero() }\n"
    );
}

#[test]
fn a_push_runs_the_repositorys_own_hooks_and_none_from_the_tree() {
    let publishing = Publishing::new();
    let marks = publishing.bench.dir.path();
    let hook = |path: &Path, mark: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            format!("#!/bin/sh\ntouch {}\n", marks.join(mark).display()),
        )
        .unwrap();
        Command::new("chmod").arg("+x").arg(path).status().unwrap();
    };
    hook(
        &publishing.bench.checkout.join(".git/hooks/pre-push"),
        "own",
    );
    git(
        &publishing.bench.checkout,
        &["config", "core.hooksPath", "hooks"],
    );
    hook(&publishing.place.tree.join("hooks/pre-push"), "agents");

    assert_eq!(publishing.publish().unwrap(), opened());
    assert!(marks.join("own").exists());
    assert!(!marks.join("agents").exists());
}

#[test]
fn a_pull_request_is_read_as_open_merged_or_closed() {
    let publishing = Publishing::new();
    let forge = publishing.forge();
    let pull_request = PrRef::parse("acme/widgets#7").unwrap();
    for (said, state) in [
        ("OPEN", PrState::Open),
        ("MERGED", PrState::Merged),
        ("CLOSED", PrState::Closed),
    ] {
        fs::write(publishing.tool_file("state"), said).unwrap();
        assert_eq!(forge.state(&pull_request).unwrap(), state);
    }
    fs::write(publishing.tool_file("state"), "DRAFT").unwrap();
    assert!(matches!(
        forge.state(&pull_request),
        Err(ForgeError::Unreadable { .. })
    ));
    let calls = fs::read_to_string(publishing.tool_file("calls")).unwrap();
    assert!(calls.contains("pr view 7 --repo acme/widgets"), "{calls}");
}
