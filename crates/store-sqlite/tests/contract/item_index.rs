//! The contract of the search index: the text of each item, searched by its words within its
//! project and the stages asked for, whatever operators the phrase holds; the vectors kept with the
//! model and version that made them; and which items still want indexing.

use super::*;

use yw_app::ports::{IndexedText, ItemScope, ModelId, Vector};
use yw_domain::item::{ItemState, Stage};

contract!(
    an_items_text_is_found_by_any_of_its_words_within_its_project_and_scope,
    a_phrase_holding_search_operators_is_searched_as_its_words,
    an_item_wants_indexing_until_its_text_and_a_vector_of_the_model_and_version_are_stored,
    a_vector_is_read_back_exactly_and_only_for_the_model_and_version_that_made_it,
);

fn text(title: &str, summary: &str, notes: &str) -> IndexedText {
    IndexedText {
        title: title.to_owned(),
        summary: summary.to_owned(),
        notes: notes.to_owned(),
    }
}

fn model(version: &str) -> ModelId {
    ModelId::new("tiny-model", version).unwrap()
}

async fn put_text(store: &Arc<dyn Store>, project: ProjectId, item: ItemId, indexed: IndexedText) {
    let mut tx = store.begin().await.unwrap();
    tx.put_indexed_text(project, item, &indexed).await.unwrap();
    tx.commit().await.unwrap();
}

async fn put_vector(store: &Arc<dyn Store>, item: ItemId, made_by: &ModelId, values: &[f32]) {
    let mut tx = store.begin().await.unwrap();
    tx.put_item_vector(A, item, made_by, &Vector::new(values.to_vec()).unwrap())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn close_item(store: &Arc<dyn Store>, item: ItemId) {
    let mut tx = store.begin().await.unwrap();
    let state = tx.item_state(A, item).await.unwrap().unwrap();
    let closed = ItemState {
        status: ItemStatus::Dropped,
        stage: Stage::Closed,
        ..state
    };
    tx.save_item_state(A, &closed).await.unwrap();
    tx.commit().await.unwrap();
}

async fn hits(
    store: &Arc<dyn Store>,
    project: ProjectId,
    phrase: &str,
    scope: ItemScope,
) -> BTreeSet<ItemId> {
    let mut tx = store.read().await.unwrap();
    tx.text_hits(project, phrase, scope, 50)
        .await
        .unwrap()
        .into_iter()
        .collect()
}

async fn an_items_text_is_found_by_any_of_its_words_within_its_project_and_scope(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    put_text(&store, A, FIRST, text("Invoice export breaks", "", "")).await;
    put_text(
        &store,
        A,
        SECOND,
        text("Totals drift", "", "the invoice is late"),
    )
    .await;
    put_text(
        &store,
        A,
        THIRD,
        text("Rounding", "every invoice rounds down", ""),
    )
    .await;
    put_text(&store, B, GADGET, text("Invoice gadget", "", "")).await;
    close_item(&store, SECOND).await;

    assert_eq!(
        hits(&store, A, "invoice", ItemScope::Any).await,
        BTreeSet::from([FIRST, SECOND, THIRD])
    );
    assert_eq!(
        hits(&store, A, "INVOICE late", ItemScope::Open).await,
        BTreeSet::from([FIRST, THIRD])
    );
    assert_eq!(
        hits(&store, A, "invoice", ItemScope::Closed).await,
        BTreeSet::from([SECOND])
    );
    assert_eq!(
        hits(&store, A, "drift rounding", ItemScope::Any).await,
        BTreeSet::from([SECOND, THIRD])
    );
    assert_eq!(
        hits(&store, B, "invoice", ItemScope::Any).await,
        BTreeSet::from([GADGET])
    );
}

async fn a_phrase_holding_search_operators_is_searched_as_its_words(store: Arc<dyn Store>) {
    seed(&store).await;
    put_text(&store, A, FIRST, text("Invoice export breaks", "", "")).await;
    put_text(&store, A, SECOND, text("Totals drift", "", "")).await;

    for phrase in [
        "invoice\"",
        "\"invoice",
        "invoice*",
        "(invoice",
        "invoice)",
        "title:invoice",
        "invoice:",
        "^invoice",
        "-invoice",
        "+invoice",
        "{invoice}",
        "invoice'",
        "invoice AND",
        "OR invoice",
        "NOT invoice",
        "NEAR(invoice",
        "invoice,",
    ] {
        assert_eq!(
            hits(&store, A, phrase, ItemScope::Any).await,
            BTreeSet::from([FIRST]),
            "{phrase}"
        );
    }
    assert_eq!(
        hits(&store, A, "\"*():^-+", ItemScope::Any).await,
        BTreeSet::new()
    );
}

async fn an_item_wants_indexing_until_its_text_and_a_vector_of_the_model_and_version_are_stored(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let (first, second) = (model("1"), model("2"));
    put_text(&store, A, SECOND, text("Totals drift", "", "")).await;
    put_text(&store, A, THIRD, text("Rounding", "", "")).await;
    put_vector(&store, THIRD, &first, &[1.0, 0.0]).await;

    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.unindexed_items(A, None, 10).await.unwrap(), vec![FIRST]);
    assert_eq!(
        tx.unindexed_items(A, Some(&first), 10).await.unwrap(),
        vec![FIRST, SECOND]
    );
    assert_eq!(
        tx.unindexed_items(A, Some(&second), 10).await.unwrap(),
        vec![FIRST, SECOND, THIRD]
    );
    assert_eq!(
        tx.unindexed_items(A, Some(&second), 2).await.unwrap(),
        vec![FIRST, SECOND]
    );
    assert_eq!(tx.unindexed_items(B, None, 10).await.unwrap(), vec![GADGET]);
}

async fn a_vector_is_read_back_exactly_and_only_for_the_model_and_version_that_made_it(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let (first, second) = (model("1"), model("2"));
    let values = [0.1_f32, -2.5e-7, 3.0e8, f32::MIN_POSITIVE];
    put_vector(&store, FIRST, &first, &values).await;
    put_vector(&store, SECOND, &second, &[1.0, 1.0, 1.0, 1.0]).await;
    close_item(&store, FIRST).await;

    let mut tx = store.begin().await.unwrap();
    let stored = Vector::new(values.to_vec()).unwrap();
    assert_eq!(
        tx.item_vectors(A, &first, ItemScope::Any).await.unwrap(),
        vec![(FIRST, stored.clone())]
    );
    assert_eq!(
        tx.item_vectors(A, &first, ItemScope::Open).await.unwrap(),
        vec![]
    );
    assert_eq!(
        tx.item_vector(A, FIRST, &first).await.unwrap(),
        Some(stored)
    );
    assert_eq!(tx.item_vector(A, FIRST, &second).await.unwrap(), None);
    assert_eq!(
        tx.item_vectors(B, &first, ItemScope::Any).await.unwrap(),
        vec![]
    );

    tx.delete_item_vector(A, FIRST).await.unwrap();
    assert_eq!(tx.item_vector(A, FIRST, &first).await.unwrap(), None);
    assert_eq!(
        tx.item_vectors(A, &second, ItemScope::Any)
            .await
            .unwrap()
            .len(),
        1
    );
}
