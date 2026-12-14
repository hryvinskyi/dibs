//! The outbox: the tracker actions an item change causes are written in the change's own
//! transaction, so they exist exactly when the change committed.

use yw_domain::ids::ItemId;
use yw_domain::item::{ChangeReason, FieldEdit, Severity};
use yw_domain::tracker::{ActionPayload, ActionState};

use crate::ports::Store;
use crate::use_cases::testing::{Env, document};
use crate::use_cases::{EditItem, EditItemInput};

/// A project of one GitHub repository whose board shows the severity, with alice its reader.
const TRACKED: &str = r#"{
    "repos": [{"id": "widgets", "remote": "https://github.com/acme/widgets"}],
    "tracker": {"kind": "github",
                "board": {"owner": "acme", "number": 3, "owner_type": "organization"},
                "repos": ["acme/widgets"], "default_repo": "acme/widgets", "reader": "alice",
                "fields": {"severity": "Severity"}}
}"#;

async fn tracked() -> Env {
    let env = Env::new().await;
    let mut tx = env.fakes.store.begin().await.unwrap();
    tx.put_settings(env.project, &document(TRACKED))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    env
}

fn severe(item: ItemId) -> EditItemInput {
    EditItemInput {
        severity: Some(FieldEdit::Set(Severity::S2)),
        ..EditItemInput::new(item, ChangeReason::parse("seen in production").unwrap())
    }
}

#[tokio::test]
async fn the_actions_a_change_causes_are_written_only_when_the_change_commits() {
    let env = tracked().await;
    let item = env.item("gh:acme/widgets#4").await;
    let edit = EditItem::new(&env.deps);

    env.fakes.store.fail_next_commit();
    assert!(edit.execute(&env.bob.actor, severe(item)).await.is_err());
    let mut tx = env.fakes.store.read().await.unwrap();
    assert_eq!(
        tx.item_state(env.project, item)
            .await
            .unwrap()
            .unwrap()
            .severity,
        None
    );
    assert_eq!(
        tx.tracker_actions_of(env.project, item).await.unwrap(),
        vec![]
    );
    drop(tx);

    edit.execute(&env.bob.actor, severe(item)).await.unwrap();
    let mut tx = env.fakes.store.read().await.unwrap();
    let actions = tx.tracker_actions_of(env.project, item).await.unwrap();
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(actions[0].payload, ActionPayload::SetFields);
    assert_eq!(actions[0].state, ActionState::Queued);
    assert_eq!(actions[0].author, Some(env.bob.actor.member));
}
