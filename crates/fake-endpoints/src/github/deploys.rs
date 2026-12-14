//! The stand-in's deployments, commits and pull request merges, answered as GitHub's REST
//! interface answers them: a repository's deployments newest first, a deployment's statuses
//! newest first, how one commit stands to another on the line of commits the test laid down, and
//! a pull request's merge commit.

use serde_json::{Value, json};

use super::State;
use crate::http::HttpAnswer;

/// A deployment the stand-in keeps.
#[derive(Debug, Clone)]
pub(super) struct FakeDeployment {
    pub(super) id: u64,
    pub(super) repo: String,
    pub(super) environment: String,
    pub(super) sha: String,
    pub(super) created_at: String,
    /// Each status, `(state, at)`, oldest first.
    pub(super) statuses: Vec<(String, String)>,
}

/// A pull request merged as a commit.
#[derive(Debug, Clone)]
pub(super) struct FakeMerge {
    pub(super) repo: String,
    pub(super) number: u64,
    pub(super) sha: String,
}

/// The deployments of `repo`, newest first, as JSON.
pub(super) fn deployments(state: &State, repo: &str) -> Vec<Value> {
    let mut listed: Vec<&FakeDeployment> = state
        .deployments
        .iter()
        .filter(|deployment| deployment.repo == repo)
        .collect();
    listed.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    listed
        .into_iter()
        .map(|deployment| {
            json!({
                "id": deployment.id,
                "sha": deployment.sha,
                "environment": deployment.environment,
                "created_at": deployment.created_at,
            })
        })
        .collect()
}

/// The statuses of deployment `id` of `repo`, newest first, as JSON; `None` when there is no
/// such deployment.
pub(super) fn statuses(state: &State, repo: &str, id: u64) -> Option<Vec<Value>> {
    let deployment = state
        .deployments
        .iter()
        .find(|deployment| deployment.repo == repo && deployment.id == id)?;
    Some(
        deployment
            .statuses
            .iter()
            .rev()
            .map(|(status, at)| json!({ "state": status, "created_at": at }))
            .collect(),
    )
}

/// How `head` stands to `base` in `repo`: `identical` for one commit, `ahead` when `head` comes
/// after `base` on the line the test laid down, `behind` when before, `diverged` when either is
/// not on it.
pub(super) fn compare(state: &State, repo: &str, base: &str, head: &str) -> HttpAnswer {
    let status = if base == head {
        "identical"
    } else {
        let line = state
            .lines
            .iter()
            .find(|(held, _)| held == repo)
            .map(|(_, line)| line.as_slice())
            .unwrap_or_default();
        let at = |sha: &str| line.iter().position(|known| known == sha);
        match (at(base), at(head)) {
            (Some(base), Some(head)) if base < head => "ahead",
            (Some(_), Some(_)) => "behind",
            _ => "diverged",
        }
    };
    HttpAnswer::new(200, &json!({ "status": status }).to_string())
}

/// Pull request `number` of `repo` as JSON, merged when the test merged it; `None` when the
/// number names no pull request.
pub(super) fn pull(state: &State, repo: &str, number: u64) -> Option<Value> {
    let found = state
        .issues
        .iter()
        .find(|issue| issue.repo == repo && issue.number == number && issue.pull_request)?;
    let merge = state
        .merges
        .iter()
        .find(|merge| merge.repo == repo && merge.number == number);
    Some(json!({
        "number": found.number,
        "state": found.state,
        "merged": merge.is_some(),
        "merge_commit_sha": merge.map(|merge| merge.sha.clone()),
    }))
}
