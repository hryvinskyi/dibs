//! The pull requests the forge read, each as last read with what yw made of it.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{Etag, ForgePull, ForgeRows, SeenPull, StoreResult};
use yw_domain::ids::ProjectId;
use yw_domain::member::ExternalLogin;
use yw_domain::tracker::{IssueNumber, PullEnd, TrackerRepo};

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos, opt_nanos};

/// The columns a pull request is read from.
macro_rules! pull_columns {
    () => {
        "repo, number, end_state, merged_at, updated_at, author, head_ref, head_repo, base_ref, \
         etag, reported, mergeable_told"
    };
}

fn end(f: &Fields<'_>, column: &str) -> StoreResult<Option<PullEnd>> {
    f.opt_text(column)?
        .map(|key| PullEnd::of_key(&key).ok_or_else(|| f.bad(column, key)))
        .transpose()
}

fn seen(row: &SqliteRow) -> StoreResult<SeenPull> {
    let f = Fields::of(row, "tracker_forge_pulls");
    let number = f.number("number")?;
    let told = match f.opt_int("mergeable_told")? {
        None => None,
        Some(0) => Some(false),
        Some(1) => Some(true),
        Some(other) => return Err(f.bad("mergeable_told", other)),
    };
    Ok(SeenPull {
        pull: ForgePull {
            repo: f.parse("repo", TrackerRepo::parse)?,
            number: IssueNumber::new(number).map_err(|_| f.bad("number", number))?,
            end: end(&f, "end_state")?,
            merged_at: f.opt_time("merged_at")?,
            updated_at: f.time("updated_at")?,
            author: f.opt_parse("author", ExternalLogin::parse)?,
            head_ref: f.text("head_ref")?,
            head_repo: f.opt_parse("head_repo", TrackerRepo::parse)?,
            base_ref: f.text("base_ref")?,
        },
        etag: f.opt_parse("etag", Etag::parse)?,
        reported: end(&f, "reported")?,
        mergeable_told: told,
    })
}

#[async_trait]
impl ForgeRows for SqliteTx {
    async fn forge_pull(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        number: IssueNumber,
    ) -> StoreResult<Option<SeenPull>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            pull_columns!(),
            " FROM tracker_forge_pulls WHERE project_id = ?1 AND repo = ?2 AND number = ?3"
        ))
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(int(number.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(seen)
            .transpose()
    }

    async fn put_forge_pull(&mut self, project: ProjectId, seen: &SeenPull) -> StoreResult<()> {
        let pull = &seen.pull;
        let statement = sqlx::query(
            "INSERT INTO tracker_forge_pulls (project_id, repo, number, end_state, merged_at, \
             updated_at, author, head_ref, head_repo, base_ref, etag, reported, mergeable_told) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) \
             ON CONFLICT (project_id, repo, number) DO UPDATE SET \
             end_state = excluded.end_state, merged_at = excluded.merged_at, \
             updated_at = excluded.updated_at, author = excluded.author, \
             head_ref = excluded.head_ref, head_repo = excluded.head_repo, \
             base_ref = excluded.base_ref, etag = excluded.etag, reported = excluded.reported, \
             mergeable_told = excluded.mergeable_told",
        )
        .bind(int(project.get())?)
        .bind(pull.repo.as_str().to_owned())
        .bind(int(pull.number.get())?)
        .bind(pull.end.map(PullEnd::key))
        .bind(opt_nanos(pull.merged_at)?)
        .bind(nanos(pull.updated_at)?)
        .bind(pull.author.as_ref().map(|login| login.as_str().to_owned()))
        .bind(pull.head_ref.clone())
        .bind(pull.head_repo.as_ref().map(|repo| repo.as_str().to_owned()))
        .bind(pull.base_ref.clone())
        .bind(seen.etag.as_ref().map(|etag| etag.as_str().to_owned()))
        .bind(seen.reported.map(PullEnd::key))
        .bind(seen.mergeable_told.map(i64::from));
        self.run(statement).await?;
        Ok(())
    }

    async fn open_forge_pulls(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<SeenPull>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            pull_columns!(),
            " FROM tracker_forge_pulls WHERE project_id = ?1 AND repo = ?2 \
             AND end_state IS NULL ORDER BY number"
        ))
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned());
        self.all(statement).await?.iter().map(seen).collect()
    }
}
