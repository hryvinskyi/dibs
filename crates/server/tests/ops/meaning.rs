//! Matching by meaning as the server sets it up from its configuration: the local model loaded from
//! the directory the operator names finds an item that shares no word with the phrase searched,
//! and a directory whose files do not check out leaves the server matching by words, with the
//! files at fault named in its log.
//!
//! The model's files are large and fetched from outside, so the model's test runs where
//! `YW_TEST_EMBED_MODEL_DIR` names their directory. CI fetches them and sets it, so there, its
//! absence is a failure; elsewhere the test reports that it did not run.

use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;

use yw_app::ports::TextRole;
use yw_app::use_cases::{CreateItemInput, InitProjectInput, NewMember};
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::item::Title;
use yw_domain::member::DisplayName;
use yw_domain::project::ProjectSlug;
use yw_search::{Indexer, MeaningUsed, SearchItems};
use yw_server::adapters::BroadcastNotifier;
use yw_server::config::EmbedConfig;
use yw_server::meaning::meaning;
use yw_server::serve::use_cases;
use yw_store_sqlite::SqliteStore;

use crate::support::{Place, Server};

/// The directory of the model's files for this run, `None` when the test does not run here.
///
/// # Panics
/// When `CI` is set and the directory is not: CI fetches the files, so their absence is a fault.
fn model_dir(lookup: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let set = |var: &str| lookup(var).filter(|value| !value.trim().is_empty());
    if let Some(dir) = set("YW_TEST_EMBED_MODEL_DIR") {
        return Some(PathBuf::from(dir));
    }
    assert!(
        set("CI").is_none(),
        "CI fetches the embedding model's files: YW_TEST_EMBED_MODEL_DIR must name their directory"
    );
    eprintln!(
        "the embedding model's test did not run: set YW_TEST_EMBED_MODEL_DIR to the directory of its files"
    );
    None
}

#[tokio::test]
async fn the_model_finds_the_item_closest_in_meaning_to_a_phrase_that_shares_none_of_its_words() {
    let Some(dir) = model_dir(|var| std::env::var(var).ok()) else {
        return;
    };
    let embed = EmbedConfig {
        dir,
        threads: Some(NonZeroUsize::new(2).unwrap()),
    };
    let meaning = tokio::task::spawn_blocking(move || meaning(Some(&embed)))
        .await
        .unwrap();
    assert!(
        meaning.model().is_some(),
        "the model's files did not load: see the log above"
    );

    let place = Place::new();
    let store = Arc::new(SqliteStore::open(&place.database()).await.unwrap());
    let app = use_cases(store.clone(), Arc::new(BroadcastNotifier::new(8)));
    let created = app
        .init_project
        .execute(InitProjectInput {
            slug: ProjectSlug::parse("widgets").unwrap(),
            admin: NewMember {
                handle: Handle::parse("alice").unwrap(),
                display_name: DisplayName::parse("Alice").unwrap(),
                external_login: None,
            },
        })
        .await
        .unwrap();
    let alice = app
        .authenticate
        .execute(created.token.expose())
        .await
        .unwrap();
    let mut items: Vec<(ItemId, &str)> = Vec::new();
    for title in [
        "Refund the payment when an order is cancelled",
        "Export the monthly report as a spreadsheet",
        "Dark mode for the settings page",
        "Slow sign-in on mobile phones",
        "Translate the welcome emails into Spanish",
    ] {
        let created = app
            .create_item
            .execute(
                &alice,
                CreateItemInput::new(None, Title::parse(title).unwrap()),
            )
            .await
            .unwrap();
        items.push((created.item.item.id, title));
    }
    let title_of = |item: ItemId| {
        items
            .iter()
            .find(|(id, _)| *id == item)
            .map_or("an item the test did not create", |(_, title)| *title)
    };
    let report = Indexer::new(store.clone(), meaning.clone())
        .execute()
        .await
        .unwrap();
    assert_eq!(report.embedded, items.len(), "{report:?}");

    let answer = SearchItems::new(store.clone(), meaning)
        .execute(&alice, "give customers their money back", 10)
        .await
        .unwrap();

    assert_eq!(answer.meaning, MeaningUsed::On);
    let found: Vec<&str> = answer.hits.iter().map(|hit| title_of(hit.item)).collect();
    assert_eq!(
        found.first().copied(),
        Some("Refund the payment when an order is cancelled"),
        "{found:?}"
    );
    assert!(
        !found.contains(&"Dark mode for the settings page"),
        "an item unrelated to the phrase matched: {found:?}"
    );
    store.close().await;
}

#[tokio::test]
async fn a_phrase_searched_with_is_embedded_apart_from_the_same_text_as_an_items_own() {
    let Some(dir) = model_dir(|var| std::env::var(var).ok()) else {
        return;
    };
    let embed = EmbedConfig {
        dir,
        threads: Some(NonZeroUsize::MIN),
    };
    let meaning = tokio::task::spawn_blocking(move || meaning(Some(&embed)))
        .await
        .unwrap();
    let embedder = meaning
        .embedder()
        .unwrap_or_else(|| panic!("the model's files did not load: see the log above"));
    let text = vec!["Refund the payment when an order is cancelled".to_owned()];

    let document = embedder.embed(&text, TextRole::Document).await.unwrap();
    let again = embedder.embed(&text, TextRole::Document).await.unwrap();
    let query = embedder.embed(&text, TextRole::Query).await.unwrap();

    assert_eq!(
        document, again,
        "one text embedded twice as an item's lies in one place"
    );
    assert_ne!(
        query, document,
        "a phrase searched with is embedded with the prefix the model prescribes for queries"
    );
}

#[test]
fn a_model_directory_whose_files_do_not_check_out_is_named_in_the_log_and_the_server_serves_by_words()
 {
    let place = Place::new();
    let models = place.path("models");
    std::fs::create_dir(&models).unwrap();
    std::fs::write(models.join("config.json"), b"{}").unwrap();

    let server = Server::spawn(&place.database(), &[("YW_EMBED_MODEL_DIR", &models)]);

    let entry = server
        .logged_before_listening("matching by meaning is off; the model directory cannot be used")
        .unwrap_or_else(|| panic!("the server did not say why matching by meaning is off"));
    let error = entry["fields"]["error"].as_str().unwrap_or_default();
    for file in ["config.json", "tokenizer.json", "model.safetensors"] {
        assert!(error.contains(file), "{file} is not named in: {error}");
    }
}
