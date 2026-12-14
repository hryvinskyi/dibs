//! What the reading of the tracker found: deployments seen, answers of whether one commit
//! contains another, merged pull requests with their merge commits or when the tracker last
//! refused to show them, and the environments each commit reached.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{
    DeploymentProgress, Etag, MergedPull, SeenDeployment, StoreResult, TrackerIngestRows,
};
use yw_domain::commit::CommitSha;
use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::Environment;
use yw_domain::tracker::{IssueNumber, TrackerRepo};

use crate::SqliteTx;
use crate::codec::{Fields, int, nanos, opt_nanos};

/// The columns a deployment is read from.
macro_rules! deployment_columns {
    () => {
        "repo, deployment_id, environment, commit_sha, created_at, progress, statuses_etag"
    };
}

/// The columns a pull request is read from.
macro_rules! pull_columns {
    () => {
        "repo, number, item_id, merge_commit, etag, unread_at"
    };
}

const fn progress_key(progress: DeploymentProgress) -> &'static str {
    match progress {
        DeploymentProgress::Pending => "pending",
        DeploymentProgress::Succeeded => "succeeded",
        DeploymentProgress::Ended => "ended",
    }
}

fn progress_of(f: &Fields<'_>) -> StoreResult<DeploymentProgress> {
    let key = f.text("progress")?;
    [
        DeploymentProgress::Pending,
        DeploymentProgress::Succeeded,
        DeploymentProgress::Ended,
    ]
    .into_iter()
    .find(|progress| progress_key(*progress) == key)
    .ok_or_else(|| f.bad("progress", &key))
}

fn deployment(row: &SqliteRow) -> StoreResult<SeenDeployment> {
    let f = Fields::of(row, "tracker_deployments");
    Ok(SeenDeployment {
        repo: f.parse("repo", TrackerRepo::parse)?,
        id: f.number("deployment_id")?,
        environment: f.parse("environment", Environment::parse)?,
        commit: f.parse("commit_sha", CommitSha::parse)?,
        created_at: f.time("created_at")?,
        progress: progress_of(&f)?,
        statuses_etag: f.opt_parse("statuses_etag", Etag::parse)?,
    })
}

fn pull(row: &SqliteRow) -> StoreResult<MergedPull> {
    let f = Fields::of(row, "tracker_pulls");
    Ok(MergedPull {
        repo: f.parse("repo", TrackerRepo::parse)?,
        number: {
            let number = f.number("number")?;
            IssueNumber::new(number).map_err(|_| f.bad("number", number))?
        },
        item: ItemId(f.number("item_id")?),
        merge_commit: f.opt_parse("merge_commit", CommitSha::parse)?,
        etag: f.opt_parse("etag", Etag::parse)?,
        unread_at: f.opt_time("unread_at")?,
    })
}

#[async_trait]
impl TrackerIngestRows for SqliteTx {
    async fn tracker_deployment(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        id: u64,
    ) -> StoreResult<Option<SeenDeployment>> {
        let sql = concat!(
            "SELECT ",
            deployment_columns!(),
            " FROM tracker_deployments \
             WHERE project_id = ?1 AND repo = ?2 AND deployment_id = ?3"
        );
        let statement = sqlx::query(sql)
            .bind(int(project.get())?)
            .bind(repo.as_str().to_owned())
            .bind(int(id)?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(deployment)
            .transpose()
    }

    async fn put_tracker_deployment(
        &mut self,
        project: ProjectId,
        seen: &SeenDeployment,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_deployments (project_id, repo, deployment_id, environment, \
             commit_sha, created_at, progress, statuses_etag) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
             ON CONFLICT (project_id, repo, deployment_id) DO UPDATE SET \
             environment = excluded.environment, commit_sha = excluded.commit_sha, \
             created_at = excluded.created_at, progress = excluded.progress, \
             statuses_etag = excluded.statuses_etag",
        )
        .bind(int(project.get())?)
        .bind(seen.repo.as_str().to_owned())
        .bind(int(seen.id)?)
        .bind(seen.environment.as_str().to_owned())
        .bind(seen.commit.as_str().to_owned())
        .bind(nanos(seen.created_at)?)
        .bind(progress_key(seen.progress))
        .bind(
            seen.statuses_etag
                .as_ref()
                .map(|etag| etag.as_str().to_owned()),
        );
        self.run(statement).await?;
        Ok(())
    }

    async fn pending_tracker_deployments(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<SeenDeployment>> {
        let sql = concat!(
            "SELECT ",
            deployment_columns!(),
            " FROM tracker_deployments \
             WHERE project_id = ?1 AND progress = 'pending' AND created_at >= ?2 \
             ORDER BY created_at, repo, deployment_id"
        );
        let statement = sqlx::query(sql)
            .bind(int(project.get())?)
            .bind(nanos(since)?);
        self.all(statement).await?.iter().map(deployment).collect()
    }

    async fn latest_tracker_deployments(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<SeenDeployment>> {
        let sql = concat!(
            "SELECT ",
            deployment_columns!(),
            " FROM tracker_deployments AS d \
             WHERE project_id = ?1 AND repo = ?2 AND progress = 'succeeded' \
             AND NOT EXISTS (SELECT 1 FROM tracker_deployments AS later \
                 WHERE later.project_id = d.project_id AND later.repo = d.repo \
                 AND later.environment = d.environment AND later.progress = 'succeeded' \
                 AND (later.created_at > d.created_at OR (later.created_at = d.created_at \
                      AND later.deployment_id > d.deployment_id))) \
             ORDER BY environment"
        );
        let statement = sqlx::query(sql)
            .bind(int(project.get())?)
            .bind(repo.as_str().to_owned());
        self.all(statement).await?.iter().map(deployment).collect()
    }

    async fn tracker_commit_check(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
        within: &CommitSha,
    ) -> StoreResult<Option<bool>> {
        let statement = sqlx::query(
            "SELECT contained FROM tracker_commit_checks WHERE project_id = ?1 AND repo = ?2 \
             AND commit_sha = ?3 AND within_sha = ?4",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(commit.as_str().to_owned())
        .bind(within.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| Fields::of(row, "tracker_commit_checks").flag("contained"))
            .transpose()
    }

    async fn put_tracker_commit_check(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
        within: &CommitSha,
        contained: bool,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_commit_checks (project_id, repo, commit_sha, within_sha, \
             contained) VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT (project_id, repo, commit_sha, within_sha) DO UPDATE SET \
             contained = excluded.contained",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(commit.as_str().to_owned())
        .bind(within.as_str().to_owned())
        .bind(i64::from(contained));
        self.run(statement).await?;
        Ok(())
    }

    async fn tracker_pull(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        number: IssueNumber,
    ) -> StoreResult<Option<MergedPull>> {
        let sql = concat!(
            "SELECT ",
            pull_columns!(),
            " FROM tracker_pulls \
             WHERE project_id = ?1 AND repo = ?2 AND number = ?3"
        );
        let statement = sqlx::query(sql)
            .bind(int(project.get())?)
            .bind(repo.as_str().to_owned())
            .bind(int(number.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(pull)
            .transpose()
    }

    async fn put_tracker_pull(
        &mut self,
        project: ProjectId,
        merged: &MergedPull,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_pulls (project_id, repo, number, item_id, merge_commit, etag, \
             unread_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT (project_id, repo, number) DO UPDATE \
             SET item_id = excluded.item_id, merge_commit = excluded.merge_commit, \
             etag = excluded.etag, unread_at = excluded.unread_at",
        )
        .bind(int(project.get())?)
        .bind(merged.repo.as_str().to_owned())
        .bind(int(merged.number.get())?)
        .bind(int(merged.item.0)?)
        .bind(
            merged
                .merge_commit
                .as_ref()
                .map(|sha| sha.as_str().to_owned()),
        )
        .bind(merged.etag.as_ref().map(|etag| etag.as_str().to_owned()))
        .bind(opt_nanos(merged.unread_at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn unread_tracker_pulls(
        &mut self,
        project: ProjectId,
        limit: usize,
    ) -> StoreResult<Vec<MergedPull>> {
        let sql = concat!(
            "SELECT ",
            pull_columns!(),
            " FROM tracker_pulls WHERE project_id = ?1 AND unread_at IS NOT NULL \
             ORDER BY unread_at, repo, number LIMIT ?2"
        );
        let statement = sqlx::query(sql)
            .bind(int(project.get())?)
            .bind(i64::try_from(limit).unwrap_or(i64::MAX));
        self.all(statement).await?.iter().map(pull).collect()
    }

    async fn tracker_pulls_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<MergedPull>> {
        let sql = concat!(
            "SELECT ",
            pull_columns!(),
            " FROM tracker_pulls WHERE project_id = ?1 AND item_id = ?2 \
             ORDER BY repo, number"
        );
        let statement = sqlx::query(sql)
            .bind(int(project.get())?)
            .bind(int(item.0)?);
        self.all(statement).await?.iter().map(pull).collect()
    }

    async fn tracker_pulls_in(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<MergedPull>> {
        let sql = concat!(
            "SELECT ",
            pull_columns!(),
            " FROM tracker_pulls WHERE project_id = ?1 AND repo = ?2 \
             AND merge_commit IS NOT NULL ORDER BY number"
        );
        let statement = sqlx::query(sql)
            .bind(int(project.get())?)
            .bind(repo.as_str().to_owned());
        self.all(statement).await?.iter().map(pull).collect()
    }

    async fn put_tracker_reached(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
        environment: &Environment,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_reached (project_id, repo, commit_sha, environment, at) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT (project_id, repo, commit_sha, environment) DO NOTHING",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(commit.as_str().to_owned())
        .bind(environment.as_str().to_owned())
        .bind(nanos(at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn tracker_reached(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> StoreResult<Vec<Environment>> {
        let statement = sqlx::query(
            "SELECT environment FROM tracker_reached WHERE project_id = ?1 AND repo = ?2 \
             AND commit_sha = ?3 ORDER BY environment",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(commit.as_str().to_owned());
        self.all(statement)
            .await?
            .iter()
            .map(|row| Fields::of(row, "tracker_reached").parse("environment", Environment::parse))
            .collect()
    }
}
