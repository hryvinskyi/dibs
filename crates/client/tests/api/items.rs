//! Who the caller is, items, claims, status, edit checks and grants.

use std::collections::BTreeMap;

use time::Duration;

use yw_client::ClientError;
use yw_client::api::{
    AskOutcome, ClaimOutcome, ClaimRequest, EditCheckRequest, GrantAskRequest, GrantRequest,
    ItemFilter, NewItem, ReviewRequest, TakeOverRequest, Verdict,
};
use yw_client::verdicts::edit_verdicts;
use yw_domain::edit::ReportedEdits;
use yw_domain::ids::ItemId;
use yw_domain::item::{ExternalRef, ItemKey, ItemStatus};
use yw_domain::member::Role;
use yw_domain::paths::RelPath;
use yw_domain::repo::RepoId;

use crate::support::{World, client, run, session};

fn new_item(reference: &str, title: &str) -> NewItem {
    NewItem {
        external_ref: Some(ExternalRef::parse(reference).unwrap()),
        title: title.parse().unwrap(),
    }
}

fn paths(texts: &[&str]) -> Vec<RelPath> {
    texts
        .iter()
        .map(|text| RelPath::parse(text).unwrap())
        .collect()
}

#[test]
fn me_names_the_caller_their_project_and_settings_that_parse() {
    let world = World::new();
    let me = run(world.client(&world.bob).me()).unwrap();
    assert_eq!(me.member.handle.as_str(), "bob");
    assert_eq!(me.member.role, Role::Member);
    assert_eq!(me.project.slug.as_str(), "acme");
    let ids: Vec<&str> = me.repos.iter().map(|repo| repo.id.as_str()).collect();
    assert_eq!(ids, ["api", "web"]);
    assert_eq!(
        me.repos[0].remote.as_ref().unwrap().as_str(),
        "github.com/acme/api"
    );
    let settings = me.project_settings().unwrap();
    assert_eq!(settings.stale_after(), Duration::hours(1));
    let members = run(world.client(&world.bob).members()).unwrap();
    let handles: Vec<&str> = members.iter().map(|m| m.handle.as_str()).collect();
    assert_eq!(handles, ["alice", "bob"]);
}

#[test]
fn an_item_is_created_once_found_by_its_reference_and_claimed() {
    let world = World::new();
    let alice = world.client(&world.alice);
    run(async {
        let created = alice
            .create_item(&new_item("gh:acme/api#1", "Fix billing"))
            .await
            .unwrap();
        assert!(created.created);
        assert_eq!(created.item.repo.as_ref().map(RepoId::as_str), Some("api"));
        let again = alice
            .create_item(&new_item("gh:acme/api#1", "Fix billing"))
            .await
            .unwrap();
        assert!(!again.created);
        assert_eq!(again.item.id, created.item.id);

        let key = ItemKey::parse("gh:acme/api#1").unwrap();
        assert_eq!(alice.resolve(&key).await.unwrap(), created.item.id);
        assert_eq!(
            alice.resolve(&ItemKey::Local(ItemId(77))).await.unwrap(),
            ItemId(77)
        );
        let missing = alice
            .resolve(&ItemKey::parse("gh:acme/api#99").unwrap())
            .await
            .unwrap_err();
        assert_eq!(missing.code(), "not_found");
        assert!(missing.to_string().contains("yw new gh:acme/api#99"));

        let laptop = session(&alice, "laptop/cli").await;
        let claimed = alice
            .claim(
                created.item.id,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: laptop.session_id,
                    areas: vec!["billing".to_owned()],
                    kind: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(claimed.outcome, ClaimOutcome::New);
        assert_eq!(claimed.claim.holder.as_str(), "alice");
        let areas: Vec<String> = claimed
            .claim
            .areas
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(areas, ["api:billing"]);

        let mine = alice
            .items(&ItemFilter {
                holder: Some("alice".parse().unwrap()),
                ..ItemFilter::default()
            })
            .await
            .unwrap();
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].status, ItemStatus::Claimed);
        let open = alice
            .items(&ItemFilter {
                status: Some(ItemStatus::Open),
                ..ItemFilter::default()
            })
            .await
            .unwrap();
        assert!(open.is_empty());
        let detail = alice.item(created.item.id).await.unwrap();
        assert_eq!(detail.claim.unwrap().session_id, laptop.session_id);
    });
}

#[test]
fn another_member_in_the_way_is_a_conflict_naming_them() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let first = alice
            .create_item(&new_item("gh:acme/api#1", "Billing"))
            .await
            .unwrap()
            .item
            .id;
        let second = bob
            .create_item(&new_item("gh:acme/api#2", "Also billing"))
            .await
            .unwrap()
            .item
            .id;
        let alice_session = session(&alice, "laptop/cli").await.session_id;
        let bob_session = session(&bob, "desktop/cli").await.session_id;
        alice
            .claim(
                first,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: alice_session,
                    areas: vec!["api:billing".to_owned()],
                    kind: None,
                },
            )
            .await
            .unwrap();

        let held = bob
            .claim(
                first,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: bob_session,
                    areas: Vec::new(),
                    kind: None,
                },
            )
            .await
            .unwrap_err();
        let ClientError::Conflict { code, details, .. } = &held else {
            panic!("{held:?}");
        };
        assert_eq!(code, "held");
        assert_eq!(details.holder.as_ref().unwrap().as_str(), "alice");
        assert!(details.last_seen.is_some());

        let area = bob
            .claim(
                second,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: bob_session,
                    areas: vec!["billing".to_owned()],
                    kind: None,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(area.code(), "area_held");
        let details = area.details().unwrap();
        assert_eq!(details.item, Some(first));
        assert_eq!(details.area.as_ref().unwrap().to_string(), "api:billing");

        let unknown = bob
            .claim(
                second,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: bob_session,
                    areas: vec!["nowhere".to_owned()],
                    kind: None,
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(unknown, ClientError::Refused { status: 422, .. }));
        assert_eq!(unknown.code(), "unknown_area");

        let status = bob.status().await.unwrap();
        assert_eq!(status.live.len(), 1);
        assert_eq!(status.holds[0].holder.as_str(), "alice");
        assert_eq!(status.holds[0].area.to_string(), "api:billing");
    });
}

#[test]
fn edit_checks_answer_per_path_and_ungoverned_paths_need_no_server() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let item = alice
            .create_item(&new_item("gh:acme/api#1", "Billing"))
            .await
            .unwrap()
            .item
            .id;
        let alice_session = session(&alice, "laptop/cli").await.session_id;
        alice
            .claim(
                item,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: alice_session,
                    areas: vec!["billing".to_owned()],
                    kind: None,
                },
            )
            .await
            .unwrap();
        let bob_session = session(&bob, "desktop/cli").await.session_id;
        let request = EditCheckRequest {
            session_id: bob_session,
            repo: RepoId::parse("api").unwrap(),
            paths: paths(&["README.md", "src/billing/a.rs", "src/search/b.rs"]),
            reserve: false,
            checkout: None,
            branch: None,
            worktree: None,
        };
        let verdicts = bob.edit_check(&request).await.unwrap().verdicts;
        assert_eq!(verdicts.len(), 3);
        assert_eq!(verdicts[0].verdict, Verdict::Allowed);
        assert!(matches!(
            &verdicts[1].verdict,
            Verdict::HeldBy { holder: Some(holder), item: held, .. }
                if holder.as_str() == "alice" && *held == item
        ));
        assert_eq!(verdicts[2].verdict, Verdict::NeedsClaim);

        let settings = bob.me().await.unwrap().project_settings().unwrap();
        let merged = edit_verdicts(&bob, &settings, &request).await.unwrap();
        assert_eq!(merged, verdicts);

        let offline = client(&yw_test_server::unreachable().unwrap(), &world.bob.token);
        let ungoverned = EditCheckRequest {
            paths: paths(&["README.md", "docs/guide.md"]),
            ..request.clone()
        };
        let local = edit_verdicts(&offline, &settings, &ungoverned)
            .await
            .unwrap();
        assert!(local.iter().all(|v| v.verdict == Verdict::Allowed));
        assert_eq!(local[1].path.as_str(), "docs/guide.md");
        let governed = edit_verdicts(&offline, &settings, &request)
            .await
            .unwrap_err();
        assert!(governed.is_unavailable());
    });
}

#[test]
fn a_holder_grants_another_member_edits_for_their_item() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let alice_item = alice
            .create_item(&new_item("gh:acme/api#1", "Billing"))
            .await
            .unwrap()
            .item
            .id;
        let bob_item = bob
            .create_item(&new_item("gh:acme/api#2", "Search"))
            .await
            .unwrap()
            .item
            .id;
        let alice_session = session(&alice, "laptop/cli").await.session_id;
        let bob_session = session(&bob, "desktop/cli").await.session_id;
        for (who, item, session, area) in [
            (&alice, alice_item, alice_session, "billing"),
            (&bob, bob_item, bob_session, "search"),
        ] {
            who.claim(
                item,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: session,
                    areas: vec![area.to_owned()],
                    kind: None,
                },
            )
            .await
            .unwrap();
        }
        let granted = alice
            .grant(&GrantRequest {
                item: bob_item,
                area: "billing".to_owned(),
                to: "bob".parse().unwrap(),
            })
            .await
            .unwrap();
        assert!(granted.created);
        assert_eq!(granted.grant.from.as_str(), "alice");
        let check = bob
            .edit_check(&EditCheckRequest {
                session_id: bob_session,
                repo: RepoId::parse("api").unwrap(),
                paths: paths(&["src/billing/a.rs"]),
                reserve: false,
                checkout: None,
                branch: None,
                worktree: None,
            })
            .await
            .unwrap();
        assert!(matches!(
            &check.verdicts[0].verdict,
            Verdict::Granted { by: Some(by), .. } if by.as_str() == "alice"
        ));
        let revoked = alice.revoke_grant(granted.grant.id).await.unwrap();
        assert_eq!(revoked.grant.id, granted.grant.id);
        let self_grant = bob
            .grant(&GrantRequest {
                item: bob_item,
                area: "search".to_owned(),
                to: "bob".parse().unwrap(),
            })
            .await
            .unwrap_err();
        assert_eq!(self_grant.code(), "self_grant");
    });
}

#[test]
fn yw_grants_a_request_to_a_claim_in_review_and_an_older_client_reads_the_answer() {
    use yw_domain::grant::GrantDecision;

    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let alice_item = alice
            .create_item(&new_item("gh:acme/api#1", "Billing"))
            .await
            .unwrap()
            .item
            .id;
        let bob_item = bob
            .create_item(&new_item("gh:acme/api#2", "Search"))
            .await
            .unwrap()
            .item
            .id;
        let alice_session = session(&alice, "laptop/cli").await.session_id;
        let bob_session = session(&bob, "desktop/cli").await.session_id;
        for (who, item, session, areas) in [
            (
                &alice,
                alice_item,
                alice_session,
                vec!["billing".to_owned()],
            ),
            (&bob, bob_item, bob_session, Vec::new()),
        ] {
            who.claim(
                item,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: session,
                    areas,
                    kind: None,
                },
            )
            .await
            .unwrap();
        }
        alice
            .review(
                alice_item,
                &ReviewRequest {
                    pr: "acme/api#9".parse().unwrap(),
                    more: false,
                    head: None,
                },
            )
            .await
            .unwrap();

        let asked = bob
            .ask_grant(&GrantAskRequest {
                item: bob_item,
                area: "billing".to_owned(),
            })
            .await
            .unwrap();

        assert_eq!(asked.outcome, AskOutcome::Granted);
        assert_eq!(asked.holder.as_ref().map(|h| h.as_str()), Some("alice"));
        assert!(asked.thread_id.is_some(), "the request's conversation");
        assert_eq!(asked.decided.as_deref(), Some("in_review"));
        assert_eq!(asked.decision(), Some(GrantDecision::InReview));
        let grant_id = asked.grant_id.expect("yw gave a grant");

        /// What asking for a grant came to, as a client from before yw granted on a holder's
        /// behalf reads it: four outcomes, and no grant id or reason.
        #[derive(Debug, serde::Deserialize, PartialEq)]
        #[serde(rename_all = "snake_case")]
        enum OldOutcome {
            Asked,
            Free,
            Own,
            Granted,
        }
        #[derive(Debug, serde::Deserialize)]
        struct OldGrantAsked {
            outcome: OldOutcome,
            holder: Option<yw_domain::handle::Handle>,
        }
        let old: OldGrantAsked =
            serde_json::from_value(serde_json::to_value(&asked).unwrap()).unwrap();
        assert_eq!(
            old.outcome,
            OldOutcome::Granted,
            "the holder's grant is in force"
        );
        assert_eq!(old.holder, asked.holder);

        let check = bob
            .edit_check(&EditCheckRequest {
                session_id: bob_session,
                repo: RepoId::parse("api").unwrap(),
                paths: paths(&["src/billing/a.rs"]),
                reserve: false,
                checkout: None,
                branch: None,
                worktree: None,
            })
            .await
            .unwrap();
        assert!(matches!(
            &check.verdicts[0].verdict,
            Verdict::Granted { by: Some(by), .. } if by.as_str() == "alice"
        ));
        let revoked = alice.revoke_grant(grant_id).await.unwrap();
        assert_eq!(revoked.grant.id, grant_id);
        assert_eq!(revoked.grant.decision(), Some(GrantDecision::InReview));
    });
}

#[test]
fn a_stale_claim_is_taken_over_released_and_done() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    let item = run(async {
        let item = alice
            .create_item(&new_item("gh:acme/web#3", "Checkout"))
            .await
            .unwrap()
            .item
            .id;
        let alice_session = session(&alice, "laptop/cli").await.session_id;
        alice
            .claim(
                item,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: alice_session,
                    areas: vec!["checkout".to_owned()],
                    kind: None,
                },
            )
            .await
            .unwrap();
        let bob_session = session(&bob, "desktop/cli").await.session_id;
        let not_stale = bob
            .take_over(
                item,
                &TakeOverRequest {
                    session_id: bob_session,
                    reason: Some("picking it up".parse().unwrap()),
                    areas: Vec::new(),
                    kind: None,
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(not_stale, ClientError::Conflict { .. }));
        assert_eq!(not_stale.code(), "not_stale");
        item
    });
    world.server.advance(Duration::hours(2));
    run(async {
        let bob_session = session(&bob, "desktop/cli").await.session_id;
        let taken = bob
            .take_over(
                item,
                &TakeOverRequest {
                    session_id: bob_session,
                    reason: Some("alice is away".parse().unwrap()),
                    areas: vec!["checkout".to_owned()],
                    kind: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(taken.previous_holder.as_str(), "alice");
        assert_eq!(taken.claim.holder.as_str(), "bob");
        let not_holder = alice.release(item).await.unwrap_err();
        assert!(matches!(
            not_holder,
            ClientError::Refused { status: 403, .. }
        ));
        let released = bob.release(item).await.unwrap();
        assert_eq!(released.claim.item, item);
        let no_claim = bob.done(item, None).await.unwrap_err();
        assert_eq!(no_claim.code(), "no_claim");
        bob.claim(
            item,
            &ClaimRequest {
                branches: BTreeMap::new(),
                wide: None,
                session_id: bob_session,
                areas: Vec::new(),
                kind: None,
            },
        )
        .await
        .unwrap();
        let edited = ReportedEdits::new(Default::default(), true).unwrap();
        let heartbeat = bob
            .heartbeat(bob_session, None, None, None, &[], &edited)
            .await
            .unwrap();
        assert_eq!(heartbeat.refreshed, [item], "an edit outside every area");
        bob.done(item, None).await.unwrap();
        assert_eq!(bob.item(item).await.unwrap().item.status, ItemStatus::Done);
        let heartbeat = bob
            .heartbeat(bob_session, None, None, None, &[], &edited)
            .await
            .unwrap();
        assert!(heartbeat.refreshed.is_empty(), "the claim is done");
    });
    let log = world.server.request_log().join("\n");
    assert!(
        log.contains(r#""edits":{"areas":[],"outside":true}"#),
        "{log}"
    );
}

#[test]
fn a_takeover_without_a_reason_sends_no_reason() {
    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    let item = run(async {
        let item = alice
            .create_item(&new_item("gh:acme/web#4", "Search"))
            .await
            .unwrap()
            .item
            .id;
        let alice_session = session(&alice, "laptop/cli").await.session_id;
        alice
            .claim(
                item,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: alice_session,
                    areas: Vec::new(),
                    kind: None,
                },
            )
            .await
            .unwrap();
        item
    });
    world.server.advance(Duration::hours(2));
    run(async {
        let bob_session = session(&bob, "desktop/cli").await.session_id;
        let taken = bob
            .take_over(
                item,
                &TakeOverRequest {
                    session_id: bob_session,
                    reason: None,
                    areas: Vec::new(),
                    kind: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(taken.previous_holder.as_str(), "alice");
    });
    let sent: Vec<String> = world
        .server
        .request_log()
        .into_iter()
        .filter(|request| request.starts_with(&format!("POST /v1/items/{item}/takeover")))
        .collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].contains(r#""areas":[]"#), "{}", sent[0]);
    assert!(!sent[0].contains("reason"), "{}", sent[0]);
}

#[test]
fn the_ready_list_and_the_dependencies_are_read_and_written() {
    let world = World::new();
    let bob = world.client(&world.bob);
    run(async {
        let waiting = bob
            .create_item(&new_item("gh:acme/api#3", "Waits"))
            .await
            .unwrap()
            .item
            .id;
        let blocker = bob
            .create_item(&new_item("gh:acme/api#4", "Blocks"))
            .await
            .unwrap()
            .item
            .id;
        let added = bob.add_dependency(waiting, blocker).await.unwrap();
        assert!(added.changed);
        assert_eq!(added.blocked_by.id, blocker);
        let cycle = bob.add_dependency(blocker, waiting).await.unwrap_err();
        assert_eq!(cycle.code(), "dependency_cycle");
        assert!(matches!(cycle, ClientError::Conflict { .. }));
        let ready = bob
            .ready(&yw_client::api::PageRequest::default())
            .await
            .unwrap();
        let ready_ids: Vec<ItemId> = ready.ready.iter().map(|entry| entry.item.id).collect();
        assert_eq!(ready_ids, [blocker]);
        assert_eq!(
            ready.ready[0].link.as_deref(),
            Some("https://github.com/acme/api/issues/4")
        );
        let session = session(&bob, "laptop/ready").await.session_id;
        let claimed = bob
            .claim(
                waiting,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: session,
                    areas: Vec::new(),
                    kind: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(claimed.blocked_by[0].label(), "gh:acme/api#4");
        let status = bob.status().await.unwrap();
        assert_eq!(status.ready.ready.len(), 1);
        let removed = bob.remove_dependency(waiting, blocker).await.unwrap();
        assert!(removed.changed);
        assert!(
            !bob.remove_dependency(waiting, blocker)
                .await
                .unwrap()
                .changed
        );
    });
}

#[test]
fn a_wide_claim_is_announced_held_until_acknowledged_and_shown_in_the_status() {
    use yw_client::api::{HeldReason, WideAreaState, WideRequest};

    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let alices = alice
            .create_item(&new_item("gh:acme/api#1", "Invoices"))
            .await
            .unwrap()
            .item
            .id;
        let bobs = bob
            .create_item(&new_item("gh:acme/api#2", "Upgrade the client"))
            .await
            .unwrap()
            .item
            .id;
        let alice_session = session(&alice, "laptop/cli").await.session_id;
        let bob_session = session(&bob, "desk/cli").await.session_id;
        alice
            .claim(
                alices,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    session_id: alice_session,
                    areas: vec!["billing".to_owned()],
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        let wide = bob
            .claim(
                bobs,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    session_id: bob_session,
                    areas: Vec::new(),
                    wide: Some(WideRequest {
                        areas: vec!["billing".to_owned(), "search".to_owned()],
                        reason: "Upgrade the HTTP client".to_owned(),
                    }),
                    kind: None,
                },
            )
            .await
            .unwrap();
        assert!(wide.claim.areas.is_empty());
        let scope = wide.claim.wide.clone().unwrap();
        assert_eq!(scope.reason, "Upgrade the HTTP client");
        assert_eq!(scope.areas.len(), 2);
        assert_eq!(wide.announced.len(), 1);
        assert_eq!(wide.announced[0].to.as_str(), "alice");
        let request = EditCheckRequest {
            session_id: bob_session,
            repo: RepoId::parse("api").unwrap(),
            paths: paths(&["src/billing/a.rs"]),
            reserve: true,
            checkout: None,
            branch: None,
            worktree: None,
        };
        let held = bob.edit_check(&request).await.unwrap().verdicts;
        assert!(
            matches!(
                held[0].verdict,
                Verdict::HeldBy {
                    reason: HeldReason::AwaitingAck,
                    ..
                }
            ),
            "{held:?}"
        );
        let status = bob.status().await.unwrap();
        let states: Vec<WideAreaState> = status.wide[0].areas.iter().map(|a| a.state).collect();
        assert_eq!(states, [WideAreaState::Waiting, WideAreaState::Free]);
        let acked = alice.ack(wide.announced[0].message_id).await.unwrap();
        assert_eq!(acked.granted.len(), 1);
        assert_eq!(acked.granted[0].to.as_str(), "bob");
        let granted = bob.edit_check(&request).await.unwrap().verdicts;
        assert!(
            matches!(granted[0].verdict, Verdict::Granted { .. }),
            "{granted:?}"
        );
        let status = bob.status().await.unwrap();
        assert_eq!(status.wide[0].areas[0].state, WideAreaState::Granted);
    });
}

#[test]
fn a_claim_moves_to_review_and_another_members_edit_is_told_it_waits_for_the_merge() {
    use yw_client::api::{HeldReason, ReviewRequest, WorkState};
    use yw_domain::review::PrRef;

    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let item = alice
            .create_item(&new_item("gh:acme/api#5", "Rounding"))
            .await
            .unwrap()
            .item
            .id;
        let laptop = session(&alice, "laptop/cli").await;
        alice
            .claim(
                item,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    wide: None,
                    session_id: laptop.session_id,
                    areas: vec!["billing".to_owned()],
                    kind: None,
                },
            )
            .await
            .unwrap();
        let pr = PrRef::parse("acme/api#7").unwrap();
        let reviewed = alice
            .review(
                item,
                &ReviewRequest {
                    head: None,
                    pr: pr.clone(),
                    more: true,
                },
            )
            .await
            .unwrap();
        assert!(reviewed.claim.in_review());
        assert_eq!(reviewed.claim.state, WorkState::InReview);
        let review = reviewed.claim.review.unwrap();
        assert!(review.more);
        assert_eq!(
            review.prs.into_iter().collect::<Vec<_>>(),
            std::slice::from_ref(&pr)
        );
        assert_eq!(reviewed.item.id, item);

        let desk = session(&bob, "desk/cli").await;
        let answer = bob
            .edit_check(&EditCheckRequest {
                session_id: desk.session_id,
                repo: RepoId::parse("api").unwrap(),
                paths: paths(&["src/billing/round.rs"]),
                reserve: false,
                checkout: None,
                branch: None,
                worktree: None,
            })
            .await
            .unwrap();
        let Verdict::HeldBy { reason, prs, .. } = &answer.verdicts[0].verdict else {
            panic!("expected held: {:?}", answer.verdicts);
        };
        assert_eq!(*reason, HeldReason::InReview);
        assert_eq!(prs, &[pr]);
        let status = bob.status().await.unwrap();
        assert!(status.live[0].claim.in_review());
        assert_eq!(status.integration_silent_since, None);

        let refused = bob
            .review(
                item,
                &ReviewRequest {
                    head: None,
                    pr: PrRef::parse("acme/api#8").unwrap(),
                    more: false,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "not_holder");
    });
}

#[test]
fn a_named_branch_and_a_pull_requests_head_are_recorded_with_where_they_came_from() {
    use yw_client::api::{BranchSource, ReviewRequest};
    use yw_domain::radar::BranchName;
    use yw_domain::review::PrRef;

    let world = World::new();
    let alice = world.client(&world.alice);
    run(async {
        let item = alice
            .create_item(&new_item("gh:acme/api#42", "Refunds"))
            .await
            .unwrap()
            .item
            .id;
        let laptop = session(&alice, "laptop/cli").await;
        let api = RepoId::parse("api").unwrap();
        let claimed = alice
            .claim(
                item,
                &ClaimRequest {
                    branches: BTreeMap::from([(
                        "acme/api".to_owned(),
                        BranchName::parse("alice/42-refunds").unwrap(),
                    )]),
                    session_id: laptop.session_id,
                    areas: vec!["billing".to_owned()],
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(claimed.claim.branches[&api].as_str(), "alice/42-refunds");
        assert_eq!(claimed.claim.branch_sources[&api], BranchSource::Named);

        let unlisted = alice
            .claim(
                item,
                &ClaimRequest {
                    branches: BTreeMap::from([(
                        "acme/other".to_owned(),
                        BranchName::parse("alice/42-refunds").unwrap(),
                    )]),
                    session_id: laptop.session_id,
                    areas: Vec::new(),
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(unlisted.code(), "unlisted_repository");
        assert_eq!(
            unlisted
                .details()
                .and_then(|details| details.repo.as_deref()),
            Some("acme/other"),
            "the repository as the claim named it"
        );

        let reviewed = alice
            .review(
                item,
                &ReviewRequest {
                    pr: PrRef::parse("acme/api#12").unwrap(),
                    more: false,
                    head: Some(BranchName::parse("alice/42-refunds-v2").unwrap()),
                },
            )
            .await
            .unwrap();
        assert_eq!(
            reviewed.claim.branches[&api].as_str(),
            "alice/42-refunds-v2"
        );
        assert_eq!(
            reviewed.claim.branch_sources[&api],
            BranchSource::PullRequest
        );
    });
}

#[test]
fn a_feature_claim_waits_for_a_debt_held_area_and_receives_it_when_it_is_narrowed() {
    use yw_client::api::{ClaimKind, HeldReason, NarrowRequest};

    let world = World::new();
    let alice = world.client(&world.alice);
    let bob = world.client(&world.bob);
    run(async {
        let debt = alice
            .create_item(&new_item("gh:acme/api#7", "Tidy billing"))
            .await
            .unwrap()
            .item
            .id;
        let feature = bob
            .create_item(&new_item("gh:acme/api#42", "Currency"))
            .await
            .unwrap()
            .item
            .id;
        let alice_session = session(&alice, "laptop/cli").await.session_id;
        let bob_session = session(&bob, "desk/cli").await.session_id;
        let held = alice
            .claim(
                debt,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    session_id: alice_session,
                    areas: vec!["billing".to_owned()],
                    wide: None,
                    kind: Some(ClaimKind::Debt),
                },
            )
            .await
            .unwrap();
        assert_eq!(held.claim.kind, ClaimKind::Debt);
        let waiting = bob
            .claim(
                feature,
                &ClaimRequest {
                    branches: BTreeMap::new(),
                    session_id: bob_session,
                    areas: vec!["billing".to_owned()],
                    wide: None,
                    kind: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(waiting.claim.kind, ClaimKind::Feature);
        assert!(waiting.claim.areas.is_empty());
        let pending = waiting.claim.pending.values().next().unwrap();
        assert_eq!(pending.from, debt);
        assert!(pending.asked_at.is_some());
        assert_eq!(waiting.pending[0].holder.as_str(), "alice");
        assert!(waiting.pending[0].asked);
        let request = EditCheckRequest {
            session_id: bob_session,
            repo: RepoId::parse("api").unwrap(),
            paths: paths(&["src/billing/a.rs"]),
            reserve: true,
            checkout: None,
            branch: None,
            worktree: None,
        };
        let verdicts = bob.edit_check(&request).await.unwrap().verdicts;
        assert!(
            matches!(
                verdicts[0].verdict,
                Verdict::HeldBy {
                    reason: HeldReason::AwaitingHandover,
                    claim: None,
                    ..
                }
            ),
            "{verdicts:?}"
        );
        let narrowed = alice
            .narrow(
                debt,
                &NarrowRequest {
                    areas: vec!["billing".to_owned()],
                },
            )
            .await
            .unwrap();
        assert_eq!(narrowed.areas.len(), 1);
        assert_eq!(narrowed.handed_over[0].holder.as_str(), "bob");
        assert_eq!(narrowed.handed_over[0].to.id, feature);
        let allowed = bob.edit_check(&request).await.unwrap().verdicts;
        assert_eq!(allowed[0].verdict, Verdict::Allowed, "{allowed:?}");
    });
}

#[test]
fn a_heartbeat_carries_the_days_reports_and_feedback_is_kept_as_the_server_answers_it() {
    use yw_client::api::{FeedbackAbout, FeedbackRequest};
    use yw_domain::report::{
        DayCounts, DayReport, Feedback, FeedbackReason, RefusalId, ReportDay, Tally,
    };

    let world = World::new();
    let bob = world.client(&world.bob);
    run(async {
        let bob_session = session(&bob, "desktop/cli").await.session_id;
        let day = ReportDay::of(yw_test_server::START);
        let machine = yw_domain::report::MachineId::from_bits(42);
        let report = DayReport {
            day,
            counts: DayCounts::new(BTreeMap::from([(Tally::NeedsClaim, 2)]), Vec::new()).unwrap(),
        };
        let first = bob
            .heartbeat(
                bob_session,
                None,
                None,
                Some(&machine),
                std::slice::from_ref(&report),
                &ReportedEdits::default(),
            )
            .await
            .unwrap();
        assert_eq!(first.reported, [day]);
        let again = bob
            .heartbeat(
                bob_session,
                None,
                None,
                Some(&machine),
                &[report],
                &ReportedEdits::default(),
            )
            .await
            .unwrap();
        assert_eq!(again.reports_accepted, [day]);
        assert!(again.reported.is_empty());
        let given = bob
            .feedback(&FeedbackRequest {
                about: FeedbackAbout::FalseRefusal {
                    refusal: RefusalId::parse("r-7f3a").unwrap(),
                    tally: Some(Tally::NeedsClaim),
                },
                reason: FeedbackReason::parse("the claim was there").unwrap(),
            })
            .await
            .unwrap();
        assert_eq!(
            given.feedback,
            Feedback::FalseRefusal {
                refusal: RefusalId::parse("r-7f3a").unwrap(),
                tally: Some(Tally::NeedsClaim),
            }
        );
        let refused = bob
            .feedback(&FeedbackRequest {
                about: FeedbackAbout::Conflict {
                    repo: "elsewhere".parse().unwrap(),
                    path: yw_domain::paths::RelPath::parse("a.rs").unwrap(),
                },
                reason: FeedbackReason::parse("by hand").unwrap(),
            })
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "unknown_repo");
    });
    let log = world.server.request_log().join("\n");
    assert!(
        log.contains(
            r#""reports":[{"day":"2026-03-02","counts":{"needs_claim":2},"durations":[]}]"#
        ),
        "{log}"
    );
}

#[test]
fn a_heartbeat_and_a_reserving_check_that_name_their_checkout_record_its_branch() {
    use yw_client::api::OnBranch;
    use yw_domain::radar::BranchName;
    use yw_domain::session::CheckoutToken;

    let world = World::new();
    let bob = world.client(&world.bob);
    run(async {
        let item = bob
            .create_item(&new_item("gh:acme/api#8", "Refunds"))
            .await
            .unwrap()
            .item
            .id;
        let desk = session(&bob, "desk/cli").await.session_id;
        bob.claim(
            item,
            &ClaimRequest {
                branches: BTreeMap::new(),
                wide: None,
                session_id: desk,
                areas: Vec::new(),
                kind: None,
            },
        )
        .await
        .unwrap();
        let api = RepoId::parse("api").unwrap();
        let branch_of = |status: &yw_client::api::Status| {
            status.live[0]
                .claim
                .branches
                .get(&api)
                .map(ToString::to_string)
        };
        let on = OnBranch {
            repo: api.clone(),
            branch: BranchName::parse("bob/8-refunds").unwrap(),
        };
        bob.heartbeat(desk, None, Some(&on), None, &[], &ReportedEdits::default())
            .await
            .unwrap();
        assert_eq!(
            branch_of(&bob.status().await.unwrap()),
            None,
            "no checkout named"
        );
        let checkout = CheckoutToken::parse("0123456789abcdef0123456789abcdef").unwrap();
        bob.heartbeat(
            desk,
            Some(&checkout),
            Some(&on),
            None,
            &[],
            &ReportedEdits::default(),
        )
        .await
        .unwrap();
        assert_eq!(
            branch_of(&bob.status().await.unwrap()).as_deref(),
            Some("bob/8-refunds")
        );
        let request = EditCheckRequest {
            session_id: desk,
            repo: api.clone(),
            paths: paths(&["src/billing/a.rs"]),
            reserve: true,
            checkout: Some(checkout),
            branch: Some(BranchName::parse("bob/8-refunds-next").unwrap()),
            worktree: None,
        };
        bob.edit_check(&request).await.unwrap();
        assert_eq!(
            branch_of(&bob.status().await.unwrap()).as_deref(),
            Some("bob/8-refunds-next")
        );
    });
}
