//! The plain settings document, as a person writes it in a settings file or sends it to the API.
//! Nothing here is validated; [`ProjectSettings::parse`](super::ProjectSettings::parse) does that.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::EditPolicy;

/// A project's settings as written.
///
/// A project with one repository declares its `areas` and `hot` rules at the top level and lists
/// no `repos`. A project with several lists them under `repos`, each with its own areas and rules;
/// the two layouts are never mixed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsDocument {
    /// How long a claim stays live after the last sign of its own work: an edit made under it, a
    /// push of its branch, claiming it again (`24h`; 1 hour to 30 days; default 24 hours).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_after: Option<String>,
    /// How long a working claim may go without a sign of its own work before the server releases
    /// it and its item is open again (`7d`; 1 to 90 days and longer than `stale_after`; default 7
    /// days, or one day more than `stale_after` when that is 7 days or longer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_after: Option<String>,
    /// How long an area of a live claim may go with no sign of the claim's work in it — no edit
    /// made there under the claim, no declaration of it, no path of the claim's branch in it —
    /// before the server gives the area back (`7d`; 1 to 90 days; default 7 days).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_area_after: Option<String>,
    /// The tracker states, exactly as an import sends an item's `source_status`, at which a claim
    /// gives every area up and keeps its item: when an import moves a claimed item into one of
    /// them from a state that is not one (`["Ready for QA"]`; each 1 to 40 characters, each once;
    /// default none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub free_areas_at: Vec<String>,
    /// How long a request for a grant, or a wide claim's announcement, waits for the holder of the
    /// area before yw grants it on the holder's behalf when nothing else lets it grant sooner
    /// (`10m`; 1 minute to 1 day; default 10 minutes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_after: Option<String>,
    /// How often a session sends a heartbeat (`1m`; 1 to 15 minutes; default 1 minute).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heartbeat_every: Option<String>,
    /// How long a request to hand an area over from debt work to a feature waits before it is
    /// escalated to the arbiters (`30m`; 5 minutes to 24 hours; default 30 minutes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yield_escalates_after: Option<String>,
    /// Whether a governed path needs a live claim (`require-claim`, the default) or only advises
    /// (`advise`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_policy: Option<EditPolicy>,
    /// How many high or urgent messages one member may write within an hour (1 to 1000; default
    /// 10). What yw itself writes is not counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raised_per_hour: Option<u32>,
    /// The areas of the project's only repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<AreaDocument>,
    /// The hot-file rules of the project's only repository, first match wins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hot: Vec<HotRuleDocument>,
    /// The branches of the project's only repository that only some members may push to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protected_refs: Vec<ProtectedRefDocument>,
    /// Whether and how the pull requests of the project's only repository get a status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_status: Option<PrStatusDocument>,
    /// The published contracts of the project's only repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contracts: Vec<ContractDocument>,
    /// Which areas of the project's only repository depend on which others, each area by its name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub area_deps: BTreeMap<String, Vec<String>>,
    /// The project's repositories, when it has several.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos: Vec<RepoDocument>,
    /// The project's slots: shared actions one member does at a time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<SlotDocument>,
    /// The handles of the members who settle what agents do not agree on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arbiters: Vec<String>,
    /// The names the project allows for its items' modules, environments and work types.
    #[serde(default, skip_serializing_if = "ListsDocument::is_empty")]
    pub lists: ListsDocument,
}

/// The lists of names a project allows for its items' fields, as written (`[lists]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListsDocument {
    /// The modules an item may belong to (`billing`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<String>,
    /// The environments an item's symptom may be reported in (`production`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub environments: Vec<String>,
    /// The kinds of work an item may be (`code`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work_types: Vec<String>,
}

impl ListsDocument {
    /// Whether no list names anything.
    pub fn is_empty(&self) -> bool {
        self.modules.is_empty() && self.environments.is_empty() && self.work_types.is_empty()
    }
}

/// One slot as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotDocument {
    /// Its name (`deploy:prod`).
    pub name: String,
    /// The longest one hold lasts before it is renewed (`30m`; 1 minute to 24 hours).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_hold: Option<String>,
    /// How long an offer to the first waiter stands (`5m`, the default; 1 minute to 1 hour).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_for: Option<String>,
    /// How long a waiter keeps their place without a sign of life (`2h`, the default; 1 minute to
    /// 24 hours).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_wait: Option<String>,
    /// The commands that need the slot, first match wins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<CommandDocument>,
    /// Whether its commands run only inside `yw slot run`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub run_only: bool,
    /// The group of slots it excludes, one hold across the group at a time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The branches nobody but the holder may push while it is held (`api:refs/heads/main`; a
    /// project with one repository may write `refs/heads/main`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub freezes: Vec<String>,
    /// A note shown with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// One command pattern as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandDocument {
    /// A regular expression matched against one simple command (`^deploy\.sh( |$)`).
    pub matches: String,
    /// A regular expression that excludes a command `matches` matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unless: Option<String>,
}

/// One repository as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepoDocument {
    /// The repository's id (`api`).
    pub id: String,
    /// Its remote, in any form git accepts (`git@example.com:acme/api.git`).
    pub remote: String,
    /// Its areas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<AreaDocument>,
    /// Its hot-file rules, first match wins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hot: Vec<HotRuleDocument>,
    /// Its branches that only some members may push to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protected_refs: Vec<ProtectedRefDocument>,
    /// Whether and how its pull requests get a status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_status: Option<PrStatusDocument>,
    /// Its published contracts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contracts: Vec<ContractDocument>,
    /// Which of its areas depend on which others: an area by its name, the areas it depends on
    /// by their name in this repository or as `repo:area` in another.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub area_deps: BTreeMap<String, Vec<String>>,
}

/// One published contract as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContractDocument {
    /// The globs of its paths (`schema/**`).
    #[serde(default)]
    pub paths: Vec<String>,
    /// Who consumes it besides the areas that depend on its area: `repo:*` for every path of a
    /// repository, `repo:area` or a bare area of this repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consumers: Vec<String>,
}

/// One protected ref as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtectedRefDocument {
    /// The branch, `refs/heads/<name>`, or the tags, `refs/tags/<name>` or `refs/tags/<prefix>*`.
    #[serde(rename = "ref")]
    pub target: String,
    /// The handles of the members who may push to it; none means nobody pushes to it directly.
    #[serde(default)]
    pub pushers: Vec<String>,
}

/// A repository's pull-request status as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrStatusDocument {
    /// Whether its pull requests get a status (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The name the status is filed under (default `dibs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// Whether the status names the slot, its holder and their purpose (default false): everyone
    /// who can read the repository reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub describe_holder: Option<bool>,
}

/// One area as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AreaDocument {
    /// The area's name inside its repository.
    pub name: String,
    /// The globs it governs.
    #[serde(default)]
    pub paths: Vec<String>,
}

/// One hot-file rule as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HotRuleDocument {
    /// The globs the rule applies to.
    #[serde(default)]
    pub paths: Vec<String>,
    /// The rule's kind (`regenerate`, `owner`, `warn-shared`, `free`).
    pub kind: String,
    /// The area of an `owner` rule, by its name inside the same repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    /// A note shown with the verdict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The command that regenerates the rule's files, for a kind that takes one; shown with the
    /// verdict and never run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe: Option<String>,
}
