//! The contract of the tracker tokens members store: one row per member, kept whole and replaced
//! whole; a login held by one member of a project at most, whatever its case; a refusal kept from
//! its first time until the token is replaced, and marked only on the token a call used; and the
//! login a member is known by elsewhere, set once it is learnt.

use super::*;

use yw_app::ports::{
    KeyId, RefusedReason, SealedToken, StoredTrackerToken, TokenRefusal, TokenStamp,
};

contract!(
    a_tracker_token_is_one_per_member_kept_whole_and_replaced_whole,
    a_login_is_stored_by_one_member_of_a_project_whatever_its_case,
    a_refusal_is_kept_from_its_first_time_and_a_deleted_token_is_gone,
    a_tracker_token_of_no_member_fails_the_commit,
    a_members_outside_login_is_set_in_their_project_only,
);

fn login(text: &str) -> ExternalLogin {
    ExternalLogin::parse(text).unwrap()
}

fn stored(member: MemberId, who: &str, set: i64) -> StoredTrackerToken {
    StoredTrackerToken {
        member,
        sealed: SealedToken {
            key: KeyId::from_bytes([1, 2, 3, 4, 5, 6, 7, 8]),
            nonce: vec![9; 24],
            ciphertext: vec![0, 1, 2, 254, 255],
        },
        login: login(who),
        scopes: Some(vec!["repo".to_owned(), "project".to_owned()]),
        set_at: at(set),
        last_used_at: None,
        refused: None,
    }
}

async fn put(store: &Arc<dyn Store>, project: ProjectId, token: &StoredTrackerToken) {
    let mut tx = store.begin().await.unwrap();
    tx.put_tracker_token(project, token).await.unwrap();
    tx.commit().await.unwrap();
}

async fn a_tracker_token_is_one_per_member_kept_whole_and_replaced_whole(store: Arc<dyn Store>) {
    seed(&store).await;
    let alices = StoredTrackerToken {
        last_used_at: Some(at(30)),
        refused: Some(TokenRefusal {
            at: at(40),
            reason: RefusedReason::MissingPermission,
        }),
        ..stored(ALICE, "alice-gh", 20)
    };
    put(&store, A, &alices).await;
    put(&store, A, &stored(BOB, "bob-gh", 21)).await;
    put(&store, B, &stored(DAVE, "dave-gh", 22)).await;
    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.tracker_token(A, ALICE).await.unwrap(), Some(alices));
    assert_eq!(tx.tracker_token(B, ALICE).await.unwrap(), None);
    let members: Vec<MemberId> = tx
        .tracker_tokens(A)
        .await
        .unwrap()
        .into_iter()
        .map(|token| token.member)
        .collect();
    assert_eq!(members, [ALICE, BOB], "one project's, by member");
    drop(tx);

    let replaced = StoredTrackerToken {
        sealed: SealedToken {
            key: KeyId::from_bytes([8; 8]),
            nonce: vec![3; 24],
            ciphertext: vec![7; 40],
        },
        scopes: None,
        ..stored(ALICE, "alice-gh", 60)
    };
    put(&store, A, &replaced).await;
    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.tracker_token(A, ALICE).await.unwrap(),
        Some(replaced),
        "a new token brings no use or refusal of the old one"
    );
    assert_eq!(tx.tracker_tokens(A).await.unwrap().len(), 2);
}

async fn a_login_is_stored_by_one_member_of_a_project_whatever_its_case(store: Arc<dyn Store>) {
    seed(&store).await;
    put(&store, A, &stored(ALICE, "Alice-GH", 20)).await;
    let mut tx = store.begin().await.unwrap();
    assert!(
        is_duplicate(tx.put_tracker_token(A, &stored(BOB, "alice-gh", 21)).await),
        "the same login in another case"
    );
    tx.put_tracker_token(B, &stored(DAVE, "alice-gh", 21))
        .await
        .unwrap();
    tx.put_tracker_token(A, &stored(ALICE, "alice-gh", 22))
        .await
        .unwrap();
    assert_eq!(
        tx.tracker_token_holder(A, &login("ALICE-gh"))
            .await
            .unwrap(),
        Some(ALICE)
    );
    assert_eq!(
        tx.tracker_token_holder(B, &login("alice-GH"))
            .await
            .unwrap(),
        Some(DAVE)
    );
    assert_eq!(
        tx.tracker_token_holder(A, &login("bob-gh")).await.unwrap(),
        None
    );
    tx.commit().await.unwrap();
}

async fn a_refusal_is_kept_from_its_first_time_and_a_deleted_token_is_gone(store: Arc<dyn Store>) {
    seed(&store).await;
    put(&store, A, &stored(ALICE, "alice-gh", 20)).await;
    put(&store, A, &stored(BOB, "bob-gh", 20)).await;
    let used = TokenStamp::of(&stored(ALICE, "alice-gh", 20).sealed);
    let replaced = TokenStamp::of(&SealedToken {
        nonce: vec![4; 24],
        ..stored(ALICE, "alice-gh", 10).sealed
    });
    let first = TokenRefusal {
        at: at(30),
        reason: RefusedReason::Refused,
    };
    let mut tx = store.begin().await.unwrap();
    tx.mark_tracker_token_used(A, ALICE, at(25)).await.unwrap();
    assert!(
        !tx.mark_tracker_token_refused(A, ALICE, &replaced, &first)
            .await
            .unwrap(),
        "a token no longer stored"
    );
    assert!(
        tx.mark_tracker_token_refused(A, ALICE, &used, &first)
            .await
            .unwrap()
    );
    let later = TokenRefusal {
        at: at(50),
        reason: RefusedReason::Unreadable,
    };
    assert!(
        !tx.mark_tracker_token_refused(A, ALICE, &used, &later)
            .await
            .unwrap(),
        "refused already"
    );
    assert!(
        !tx.mark_tracker_token_refused(A, DAVE, &used, &first)
            .await
            .unwrap(),
        "no token to refuse"
    );
    tx.commit().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let alices = tx.tracker_token(A, ALICE).await.unwrap().unwrap();
    assert_eq!(alices.refused, Some(first));
    assert_eq!(alices.last_used_at, Some(at(25)));
    assert_eq!(
        tx.tracker_token(A, BOB).await.unwrap().unwrap().refused,
        None
    );
    assert!(tx.delete_tracker_token(A, ALICE).await.unwrap());
    assert!(!tx.delete_tracker_token(A, ALICE).await.unwrap());
    assert!(!tx.delete_tracker_token(B, BOB).await.unwrap());
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.tracker_token(A, ALICE).await.unwrap(), None);
    assert_eq!(
        tx.tracker_token_holder(A, &login("alice-gh"))
            .await
            .unwrap(),
        None
    );
    assert!(tx.tracker_token(A, BOB).await.unwrap().is_some());
}

async fn a_tracker_token_of_no_member_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    tx.put_tracker_token(A, &stored(MemberId(99), "nobody-gh", 20))
        .await
        .unwrap();
    assert!(matches!(tx.commit().await, Err(StoreError::Backend(_))));
    let mut tx = store.read().await.unwrap();
    assert!(tx.tracker_tokens(A).await.unwrap().is_empty());
}

async fn a_members_outside_login_is_set_in_their_project_only(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    tx.set_external_login(A, ALICE, &login("alice-gh"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(
        tx.member(A, ALICE).await.unwrap().unwrap().external_login,
        Some(login("alice-gh"))
    );
    assert_eq!(
        tx.member(A, BOB).await.unwrap().unwrap().external_login,
        None
    );
}
