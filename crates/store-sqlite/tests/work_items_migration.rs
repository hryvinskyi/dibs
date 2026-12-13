//! The work items migration on a database the migration before it made: existing items take a
//! rank in the order the ready list gave them and a stage from their claims, and the events
//! already stored are sorted into those the retention keeps and indexed by the items they name.

#[cfg(test)]
mod work_items_migration {
    use std::path::PathBuf;

    use sqlx::migrate::Migrator;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use tempfile::TempDir;
    use time::OffsetDateTime;

    use yw_app::ports::Store;
    use yw_domain::ids::{ItemId, ProjectId};
    use yw_domain::item::{Rank, Stage};
    use yw_store_sqlite::SqliteStore;

    static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

    /// The migration before the work items one.
    const BEFORE: i64 = 19;

    async fn database_at(version: i64, rows: &str) -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yw.db");
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        MIGRATOR.run_to(version, &pool).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(rows.to_owned()))
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        (dir, path)
    }

    /// Items 51 to 57 of priorities 2, 0, 1, 1, 0, 3 and 2, out of id order: 55 is done, 56
    /// claimed and in review, 57 claimed and worked on. An item event and a renewal are stored for
    /// 56.
    const ROWS: &str = "\
        INSERT INTO projects (id, slug, created_at) VALUES (1, 'widgets', 0);
        INSERT INTO members (project_id, id, handle, display_name, external_login, role, created_at)
            VALUES (1, 11, 'alice', 'Alice', NULL, 'admin', 0);
        INSERT INTO sessions (project_id, id, member_id, host, label, agent, push, last_seen)
            VALUES (1, 31, 11, 'laptop', 'laptop/mcp', 'agent', 0, 5);
        INSERT INTO items (project_id, id, external_ref, title, status, repo, remote, created_by,
            created_at, priority)
            VALUES (1, 51, NULL, 'Work', 'open', NULL, NULL, 11, 1, 2),
                   (1, 52, NULL, 'Work', 'open', NULL, NULL, 11, 2, 0),
                   (1, 53, NULL, 'Work', 'open', NULL, NULL, 11, 3, 1),
                   (1, 54, NULL, 'Work', 'open', NULL, NULL, 11, 4, 1),
                   (1, 55, NULL, 'Work', 'done', NULL, NULL, 11, 5, 0),
                   (1, 56, NULL, 'Work', 'claimed', NULL, NULL, 11, 6, 3),
                   (1, 57, NULL, 'Work', 'claimed', NULL, NULL, 11, 7, 2);
        INSERT INTO claims (project_id, item_id, member_id, session_id, host, areas, claimed_at,
            renewed_at, last_seen, review_prs, review_since, review_more)
            VALUES (1, 56, 11, 31, 'laptop', '[]', 10, 10, 10, '[\"acme/widgets#7\"]', 11, 0),
                   (1, 57, 11, 31, 'laptop', '[]', 10, 10, 10, NULL, NULL, NULL);
        INSERT INTO events (project_id, kind, payload, at)
            VALUES (1, 'claimed', '{\"item\": 56, \"member\": 11, \"session\": 31,
                    \"host\": \"laptop\", \"areas\": []}', 10),
                   (1, 'renewed', '{\"item\": 56, \"member\": 11, \"session\": 31,
                    \"host\": \"laptop\", \"areas\": []}', 12);
    ";

    #[tokio::test]
    async fn existing_items_are_ranked_in_ready_order_and_staged_from_their_claims() {
        let (_dir, path) = database_at(BEFORE, ROWS).await;
        let store = SqliteStore::open(&path).await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let project = ProjectId(1);

        let queue: Vec<u64> = tx
            .queue(project)
            .await
            .unwrap()
            .iter()
            .map(|queued| queued.id.get())
            .collect();
        assert_eq!(queue, [52, 55, 53, 54, 51, 57, 56], "priority, then id");

        let mut stages = Vec::new();
        for id in 51..=57 {
            stages.push(
                tx.item_state(project, ItemId(id))
                    .await
                    .unwrap()
                    .unwrap()
                    .stage,
            );
        }
        assert_eq!(
            stages,
            [
                Stage::Open,
                Stage::Open,
                Stage::Open,
                Stage::Open,
                Stage::Closed,
                Stage::InReview,
                Stage::Claimed,
            ]
        );
    }

    #[tokio::test]
    async fn stored_events_are_indexed_by_their_item_and_only_the_kept_ones_outlive_the_retention()
    {
        let (_dir, path) = database_at(BEFORE, ROWS).await;
        let store = SqliteStore::open(&path).await.unwrap();
        let mut tx = store.begin().await.unwrap();
        let project = ProjectId(1);
        let names = |events: Vec<yw_domain::event::Event>| -> Vec<&'static str> {
            events.iter().map(|event| event.kind.name()).collect()
        };

        let history = tx.item_events(project, ItemId(56), None, 10).await.unwrap();
        assert_eq!(names(history), ["renewed", "claimed"], "newest first");

        tx.delete_events_before(
            project,
            OffsetDateTime::UNIX_EPOCH + time::Duration::days(1),
        )
        .await
        .unwrap();
        let left = tx.events_after(project, None, 10).await.unwrap();
        assert_eq!(names(left), ["claimed"]);
    }

    #[tokio::test]
    async fn opening_the_database_again_keeps_the_order_members_made_since() {
        let (_dir, path) = database_at(BEFORE, ROWS).await;
        let first = SqliteStore::open(&path).await.unwrap();
        let mut tx = first.begin().await.unwrap();
        let project = ProjectId(1);
        let top = tx.queue(project).await.unwrap()[0].rank.clone();
        let mut moved = tx.item_state(project, ItemId(56)).await.unwrap().unwrap();
        moved.rank = Rank::between(None, Some(&top)).unwrap();
        tx.save_item_state(project, &moved).await.unwrap();
        tx.commit().await.unwrap();
        first.close().await;

        let again = SqliteStore::open(&path).await.unwrap();
        let mut tx = again.begin().await.unwrap();
        assert_eq!(tx.queue(project).await.unwrap()[0].id, ItemId(56));
        assert_eq!(
            tx.item_events(project, ItemId(56), None, 10)
                .await
                .unwrap()
                .len(),
            2,
            "the stored events are indexed once"
        );
    }
}
