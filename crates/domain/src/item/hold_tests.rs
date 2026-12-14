//! Holds: which facts lift which kind of hold, which state of an item already meets a hold on it,
//! and what waiting for an item to be done becomes.

use std::collections::BTreeSet;

use crate::commit::CommitSha;
use crate::ids::ItemId;
use crate::item::{
    DeploymentContents, Environment, Fact, HoldKind, ItemMilestone, ItemStatus, LiftReason,
    NeedsPerson, Reaches, UntilCommit, UntilItem, WaitFor, wait_for,
};
use crate::repo::RepoId;
use crate::review::PrRef;

const B: ItemId = ItemId(2);
const C: ItemId = ItemId(3);

/// What a deployment carries, as the application worked it out before asking.
struct Carries {
    commits: BTreeSet<CommitSha>,
    items: BTreeSet<ItemId>,
}

impl DeploymentContents for Carries {
    fn contains(&self, commit: &CommitSha) -> bool {
        self.commits.contains(commit)
    }

    fn reached(&self, item: ItemId) -> bool {
        self.items.contains(&item)
    }
}

fn sha(text: &str) -> CommitSha {
    CommitSha::parse(text).unwrap()
}

fn env(text: &str) -> Environment {
    Environment::parse(text).unwrap()
}

fn repo(text: &str) -> RepoId {
    RepoId::parse(text).unwrap()
}

fn deployed<'a>(r: &str, e: &str, contents: &'a Carries) -> Fact<'a> {
    Fact::Deployed {
        repo: repo(r),
        environment: env(e),
        commit: sha("d0d0d0d"),
        contents,
    }
}

fn pr() -> PrRef {
    PrRef::parse("acme/widgets#42").unwrap()
}

#[test]
fn each_kind_of_hold_is_lifted_by_the_facts_that_meet_it_and_by_no_other() {
    let carries_c1_and_b = Carries {
        commits: BTreeSet::from([sha("c1c1c1c")]),
        items: BTreeSet::from([B]),
    };
    let carries_nothing = Carries {
        commits: BTreeSet::new(),
        items: BTreeSet::new(),
    };
    let b_completed = Fact::ItemCompleted { item: B };
    let c_completed = Fact::ItemCompleted { item: C };
    let b_merged = Fact::PrMerged { item: B, pr: pr() };
    let c_merged = Fact::PrMerged { item: C, pr: pr() };
    let b_dropped = Fact::ItemDropped { item: B };
    let c_dropped = Fact::ItemDropped { item: C };
    let to_prod = deployed("api", "production", &carries_c1_and_b);
    let to_staging = deployed("api", "staging", &carries_c1_and_b);
    let web_to_prod = deployed("web", "production", &carries_c1_and_b);
    let empty_to_prod = deployed("api", "production", &carries_nothing);
    let facts = [
        &b_completed,
        &c_completed,
        &b_merged,
        &c_merged,
        &to_prod,
        &to_staging,
        &web_to_prod,
        &empty_to_prod,
        &b_dropped,
        &c_dropped,
    ];
    let until_b_merged = HoldKind::UntilItem(UntilItem {
        item: B,
        reaches: ItemMilestone::Merged,
    });
    let until_b_in_prod = HoldKind::UntilItem(UntilItem {
        item: B,
        reaches: ItemMilestone::Deployed(env("production")),
    });
    let until_c1_in_prod = HoldKind::UntilCommit(UntilCommit {
        repo: repo("api"),
        commit: sha("c1c1c1c"),
        environment: env("production"),
    });
    let needs_person = HoldKind::NeedsPerson(NeedsPerson {});
    // For each hold, which of the facts above lift it.
    let rows: [(&HoldKind, [bool; 10]); 4] = [
        (
            &until_b_merged,
            [
                true, false, true, false, false, false, false, false, true, false,
            ],
        ),
        (
            &until_b_in_prod,
            [
                false, false, false, false, true, false, true, false, true, false,
            ],
        ),
        (
            &until_c1_in_prod,
            [
                false, false, false, false, true, false, false, false, false, false,
            ],
        ),
        (
            &needs_person,
            [
                false, false, false, false, false, false, false, false, false, false,
            ],
        ),
    ];
    for (hold, lifts) in rows {
        for (fact, expected) in facts.iter().zip(lifts) {
            assert_eq!(
                hold.lifted_by(fact),
                expected,
                "{hold:?} by {:?}",
                fact.reason()
            );
        }
    }
}

#[test]
fn a_fact_names_itself_as_the_reason_of_the_lift() {
    let carries = Carries {
        commits: BTreeSet::new(),
        items: BTreeSet::new(),
    };
    let rows = [
        (
            Fact::ItemCompleted { item: B },
            LiftReason::ItemCompleted { item: B },
        ),
        (
            Fact::PrMerged { item: B, pr: pr() },
            LiftReason::PrMerged { item: B, pr: pr() },
        ),
        (
            Fact::ItemDropped { item: B },
            LiftReason::ItemDropped { item: B },
        ),
        (
            Fact::Deployed {
                repo: repo("api"),
                environment: env("production"),
                commit: sha("d0d0d0d"),
                contents: &carries,
            },
            LiftReason::Deployed {
                repo: repo("api"),
                environment: env("production"),
                commit: sha("d0d0d0d"),
            },
        ),
    ];
    for (fact, reason) in rows {
        assert_eq!(fact.reason(), reason);
    }
}

#[test]
fn a_hold_on_an_item_is_met_already_once_the_item_got_where_it_waits_for() {
    let until_merged = UntilItem {
        item: B,
        reaches: ItemMilestone::Merged,
    };
    let until_in_prod = UntilItem {
        item: B,
        reaches: ItemMilestone::Deployed(env("production")),
    };
    let merged = [pr()];
    // The awaited item's status and merged pull requests, and whether each hold is met already.
    let rows: [(ItemStatus, &[PrRef], bool, bool); 5] = [
        (ItemStatus::Open, &[], false, false),
        (ItemStatus::Claimed, &[], false, false),
        (ItemStatus::Claimed, &merged, true, false),
        (ItemStatus::Done, &[], true, false),
        (ItemStatus::Dropped, &[], true, true),
    ];
    for (status, prs, merged_met, deployed_met) in rows {
        assert_eq!(
            until_merged.already_met(status, prs),
            merged_met,
            "until merged, {status:?} with {prs:?}"
        );
        assert_eq!(
            until_in_prod.already_met(status, prs),
            deployed_met,
            "until deployed, {status:?} with {prs:?}"
        );
    }
}

#[test]
fn waiting_until_an_item_is_done_is_a_dependency_and_waiting_for_its_merge_or_deployment_a_hold() {
    assert_eq!(
        wait_for(B, Reaches::parse("done").unwrap()),
        WaitFor::Dependency { blocked_by: B }
    );
    assert_eq!(
        wait_for(B, Reaches::parse("merged").unwrap()),
        WaitFor::Hold(HoldKind::UntilItem(UntilItem {
            item: B,
            reaches: ItemMilestone::Merged,
        }))
    );
    assert_eq!(
        wait_for(B, Reaches::parse("deployed:production").unwrap()),
        WaitFor::Hold(HoldKind::UntilItem(UntilItem {
            item: B,
            reaches: ItemMilestone::Deployed(env("production")),
        }))
    );
    for text in ["deployed:", "deployed:Prod", "shipped", ""] {
        assert_eq!(
            Reaches::parse(text).unwrap_err().code(),
            "invalid_milestone",
            "{text:?}"
        );
    }
}
