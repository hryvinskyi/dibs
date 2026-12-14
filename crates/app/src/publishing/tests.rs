//! Opening an item's issue while a member waits, over the in-memory store.

use yw_domain::item::{ExternalRef, Title};

use super::*;
use crate::ports::{TokenStamp, UsableToken};
use crate::use_cases::testing::{Env, document};
use crate::use_cases::{CreateItem, CreateItemInput};

/// A project of one tracked repository, `acme/widgets`, whose rule publishes claimed items.
const TRACKED: &str = r#"{
    "repos": [{"id": "widgets", "remote": "https://github.com/acme/widgets"}],
    "tracker": {"kind": "github",
                "board": {"owner": "acme", "number": 3, "owner_type": "organization"},
                "repos": ["acme/widgets"], "default_repo": "acme/widgets",
                "reader": "alice",
                "publish": {"when": "claimed_or_severity", "min_severity": "S3"}}
}"#;

#[tokio::test]
async fn an_item_whose_issue_another_request_opened_since_it_was_planned_gets_no_second_opening() {
    let env = Env::new().await;
    let mut tx = env.deps.store.begin().await.unwrap();
    tx.put_settings(env.project, &document(TRACKED))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let actor = &env.bob.actor;
    let item = CreateItem::new(&env.deps)
        .execute(
            actor,
            CreateItemInput::new(None, Title::parse("Refund rounding").unwrap()),
        )
        .await
        .unwrap()
        .item
        .item
        .id;
    let publisher = Publisher::new(&env.deps);
    let mut read = Work::begin_reading_for(&*env.deps.store, actor)
        .await
        .unwrap();
    let settings = publisher.settings(&mut read).await.unwrap();
    let state = read.item_state(env.project, item).await.unwrap().unwrap();
    let plan = publisher
        .plan(&mut read, actor, &settings, &state, true, false)
        .await
        .unwrap();
    drop(read);
    let Plan::Due(due) = plan else {
        panic!("a claim publishes the item: {plan:?}");
    };

    let opened = ExternalRef::parse("gh:acme/widgets#42").unwrap();
    let mut other = Work::begin_for(&*env.deps.store, actor).await.unwrap();
    other
        .set_item_ref(env.project, item, &opened)
        .await
        .unwrap();
    other.commit_quietly().await.unwrap();

    let token = UsableToken {
        token: TrackerToken::parse("bob-token").unwrap(),
        stamp: TokenStamp::from_nonce(vec![1; 24]),
    };
    let mut work = Work::begin_for(&*env.deps.store, actor).await.unwrap();
    let filed = publisher
        .file_in(&mut work, due, token, None)
        .await
        .unwrap();
    assert!(
        matches!(&filed, Hold::Published(reference) if *reference == opened),
        "{filed:?}"
    );
    let actions = work.tracker_actions_of(env.project, item).await.unwrap();
    assert!(actions.is_empty(), "{actions:?}");
}
