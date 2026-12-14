use std::sync::Arc;

use yw_app::item_facts::{PrState, ReportedPr};
use yw_domain::commit::CommitSha;
use yw_domain::forge::ForgeRegistry;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::item::Environment;
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::review::PrRef;
use yw_domain::settings::{ProjectSettings, SettingsDocument};

use super::*;
use crate::ui::links::LinkContext;

fn links() -> LinkContext {
    let settings =
        ProjectSettings::parse(&SettingsDocument::default(), &HotRuleRegistry::standard()).unwrap();
    LinkContext::new(
        settings,
        Arc::new(RefSchemeRegistry::standard()),
        Arc::new(ForgeRegistry::standard()),
        Vec::new(),
    )
}

fn pull(state: PrState) -> ReportedPr {
    ReportedPr::new(PrRef::parse("acme/widgets#12").unwrap(), state)
}

#[test]
fn a_merged_pull_request_shows_its_merge_commit_and_where_it_went_and_the_others_show_neither() {
    let mut merged = pull(PrState::Merged);
    merged.merge_commit = Some(CommitSha::parse(&"2".repeat(40)).unwrap());
    merged.deployed_to = ["production", "staging"]
        .iter()
        .map(|name| Environment::parse(name).unwrap())
        .collect();
    let row = PullRequestRow::of(&merged, &links());
    assert_eq!(row.state, "merged");
    assert_eq!(row.merge_commit.as_deref(), Some("2222222"));
    assert_eq!(row.deployed_to, ["production", "staging"]);

    for (state, name) in [(PrState::Open, "open"), (PrState::Closed, "closed")] {
        let row = PullRequestRow::of(&pull(state), &links());
        assert_eq!(row.state, name);
        assert_eq!(row.merge_commit, None);
        assert!(row.deployed_to.is_empty());
    }
}
