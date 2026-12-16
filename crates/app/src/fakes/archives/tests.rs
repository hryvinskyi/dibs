//! An arriving project, as an import meets it through the stand-ins.

use super::*;
use crate::fakes::FakeSealer;
use crate::ports::{KeyId, StoredTrackerToken, TokenOwner, TokenSealer};
use crate::records::ItemFilter;
use crate::tracker_token::TrackerToken;
use crate::use_cases::testing::Env;
use yw_domain::member::ExternalLogin;
use yw_domain::project::ProjectSlug;

#[tokio::test]
async fn an_arriving_project_is_copied_under_its_new_id_and_is_known_to_be_here_from_then_on() {
    let there = Env::new().await;
    there.item("gh:acme/widgets#42").await;
    let alice = there.alice.actor.member;
    let owner = TokenOwner {
        project: there.project,
        member: alice,
    };
    let token = StoredTrackerToken {
        member: alice,
        sealed: FakeSealer::new(KeyId::from_bytes([1; 8]))
            .seal(&TrackerToken::parse("alice-token").unwrap(), owner)
            .unwrap(),
        login: ExternalLogin::parse("alice-gh").unwrap(),
        scopes: None,
        set_at: there.now(),
        last_used_at: None,
        refused: None,
    };
    let mut tx = there.deps.store.begin().await.unwrap();
    tx.put_tracker_token(there.project, &token).await.unwrap();
    tx.commit().await.unwrap();
    there.move_away(None).await;

    let here = Arc::new(MemoryStore::default());
    let archives = FakeArchives::new(here.clone());
    let file = Path::new("/imports/widgets.yw");
    archives.arrives(file, there.fakes.store.clone(), there.project);
    let arriving = archives.open(file).await.unwrap();
    let left = arriving.project().clone();
    assert_eq!((left.id, left.moved.as_ref()), (there.project, None));

    let into = ProjectId(900);
    let arrived = ProjectRecord {
        id: into,
        slug: ProjectSlug::parse("widgets-2").unwrap(),
        ..left
    };
    let mut tx = arriving.begin().await.unwrap();
    assert_eq!(tx.already_here().await.unwrap(), None);
    tx.insert_project(&arrived).await.unwrap();
    tx.copy_rows(into).await.unwrap();
    tx.commit().await.unwrap();

    let mut source = there.deps.store.read().await.unwrap();
    let mut copy = here.read().await.unwrap();
    let all = ItemFilter::default();
    let items = source.items(there.project, &all).await.unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(copy.items(into, &all).await.unwrap(), items);
    assert!(copy.item_state(into, items[0].id).await.unwrap().is_some());
    assert_eq!(
        copy.members(into).await.unwrap(),
        source.members(there.project).await.unwrap()
    );
    let signed_in = copy.token_by_hash(&there.alice.actor.token).await.unwrap();
    assert_eq!(signed_in.unwrap().project, into);
    assert_eq!(copy.tracker_tokens(into).await.unwrap(), [token]);

    let mut again = arriving.begin().await.unwrap();
    assert_eq!(again.already_here().await.unwrap(), Some(arrived.slug));
}
