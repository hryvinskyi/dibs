//! Which items are similar to a text over the SQLite store on a real file: with a model, only the
//! items close in meaning, whatever words they share; by words alone, only the items that hold
//! half the text's words. The embedder is a fake whose vectors the test chooses: a text lies on the
//! axis of the first phrase it contains, and close to no text when it contains none.

#[cfg(test)]
mod similar_items {
    use std::sync::Arc;

    use tempfile::TempDir;
    use time::OffsetDateTime;

    use yw_app::fakes::{Fakes, KeywordEmbedder};
    use yw_app::ports::{ItemScope, ItemSimilarity, Meaning, ModelId, SimilarTo, Store};
    use yw_app::use_cases::{CreateItemInput, InitProjectInput, NewMember, UseCases};
    use yw_app::{Actor, Dependencies};
    use yw_domain::handle::Handle;
    use yw_domain::ids::ItemId;
    use yw_domain::item::Title;
    use yw_domain::member::DisplayName;
    use yw_domain::project::ProjectSlug;
    use yw_search::{Indexer, StoredSimilarity};
    use yw_store_sqlite::SqliteStore;

    /// What the fake embedder places close: refunds are one meaning, exports another.
    const AXES: &[&[&str]] = &[&["refund", "money back"], &["export", "download"]];

    fn model() -> Meaning {
        Meaning::On(Arc::new(KeywordEmbedder::new(
            ModelId::new("tiny-model", "1").unwrap(),
            AXES,
        )))
    }

    /// A project on a fresh database file with alice its admin.
    struct World {
        store: Arc<SqliteStore>,
        app: UseCases,
        alice: Actor,
        _dir: TempDir,
    }

    impl World {
        async fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Arc::new(SqliteStore::open(&dir.path().join("yw.db")).await.unwrap());
            let fakes = Fakes::new(OffsetDateTime::UNIX_EPOCH);
            let app = UseCases::new(&Dependencies {
                store: store.clone(),
                ..fakes.dependencies()
            });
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
            Self {
                store,
                app,
                alice,
                _dir: dir,
            }
        }

        fn store(&self) -> Arc<dyn Store> {
            self.store.clone()
        }

        async fn item(&self, title: &str) -> ItemId {
            self.app
                .create_item
                .execute(
                    &self.alice,
                    CreateItemInput::new(None, Title::parse(title).unwrap()),
                )
                .await
                .unwrap()
                .item
                .item
                .id
        }

        async fn index(&self, meaning: Meaning) {
            let report = Indexer::new(self.store(), meaning).execute().await.unwrap();
            assert!(report.failed.is_empty(), "{:?}", report.failed);
        }

        async fn similar(&self, meaning: Meaning, text: &str) -> Vec<ItemId> {
            StoredSimilarity::new(self.store(), meaning)
                .similar(
                    self.alice.project,
                    &SimilarTo::Text(text.to_owned()),
                    ItemScope::Open,
                    5,
                )
                .await
                .unwrap()
                .into_iter()
                .map(|similar| similar.item)
                .collect()
        }
    }

    #[tokio::test]
    async fn a_title_sharing_only_common_words_with_an_item_is_not_similar_to_it_with_or_without_a_model()
     {
        let world = World::new().await;
        let login = world.item("Fix the login page").await;
        let close_in_meaning = world.item("Customers want their money back").await;
        let close_in_words = world.item("Refund totals rounding").await;
        let title = "Fix the rounding of refund totals";
        world.index(model()).await;

        let with_model = world.similar(model(), title).await;
        let by_words = world.similar(Meaning::Off, title).await;

        assert!(with_model.contains(&close_in_meaning), "{with_model:?}");
        assert!(!with_model.contains(&login), "{with_model:?}");
        assert_eq!(by_words, vec![close_in_words]);
    }

    #[tokio::test]
    async fn with_a_model_an_item_is_similar_only_when_close_in_meaning_however_many_words_it_shares()
     {
        let world = World::new().await;
        world.item("Invoices as CSV files for refunds").await;
        let download = world.item("Download the report").await;
        world.index(model()).await;

        let similar = world.similar(model(), "Export invoices as CSV files").await;

        assert_eq!(similar, vec![download]);
    }
}
