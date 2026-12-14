//! What yw keeps of the outside tracker beyond its actions: each token's allowance and the writes
//! made under it, the row last written for each item, where each reading left off, and the hold
//! and last end of each scheduled pass.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{PassRecord, StoreResult, TrackerStateRows};
use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::tracker::{
    AllowanceLeft, BoardFieldName, ColumnName, PassStop, RowProjection, StopReason, TokenAllowance,
    TrackerPass, WrittenRow,
};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos, opt_nanos};

fn opt_small(f: &Fields<'_>, column: &str) -> StoreResult<Option<u32>> {
    f.opt_number(column)?
        .map(|value| u32::try_from(value).map_err(|_| f.bad(column, value)))
        .transpose()
}

fn allowance(row: &SqliteRow) -> StoreResult<TokenAllowance> {
    let f = Fields::of(row, "tracker_token_state");
    let repeats = f.number("pause_repeats")?;
    Ok(TokenAllowance {
        member: MemberId(f.number("member_id")?),
        paused_until: f.opt_time("paused_until")?,
        pause_repeats: u32::try_from(repeats).map_err(|_| f.bad("pause_repeats", repeats))?,
        rest: AllowanceLeft {
            remaining: opt_small(&f, "rest_remaining")?,
            reset_at: f.opt_time("rest_reset_at")?,
        },
        graphql: AllowanceLeft {
            remaining: opt_small(&f, "graphql_remaining")?,
            reset_at: f.opt_time("graphql_reset_at")?,
        },
    })
}

fn written(row: &SqliteRow) -> StoreResult<WrittenRow> {
    let f = Fields::of(row, "tracker_rows");
    let fields: Vec<(String, Option<String>)> = f.json("fields")?;
    let fields = fields
        .into_iter()
        .map(|(name, value)| {
            BoardFieldName::parse(&name)
                .map(|name| (name, value))
                .map_err(|error| f.bad("fields", error))
        })
        .collect::<StoreResult<_>>()?;
    Ok(WrittenRow {
        item: ItemId(f.number("item_id")?),
        row: RowProjection {
            column: f.opt_parse("board_column", ColumnName::parse)?,
            fields,
        },
        at: f.time("written_at")?,
        adopted: f.flag("adopted")?,
    })
}

#[async_trait]
impl TrackerStateRows for SqliteTx {
    async fn tracker_allowance(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Option<TokenAllowance>> {
        let statement = sqlx::query(
            "SELECT member_id, paused_until, pause_repeats, rest_remaining, rest_reset_at, \
             graphql_remaining, graphql_reset_at FROM tracker_token_state WHERE project_id = ?1 AND member_id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(allowance)
            .transpose()
    }

    async fn tracker_allowances(&mut self, project: ProjectId) -> StoreResult<Vec<TokenAllowance>> {
        let statement = sqlx::query(
            "SELECT member_id, paused_until, pause_repeats, rest_remaining, rest_reset_at, \
             graphql_remaining, graphql_reset_at FROM tracker_token_state WHERE project_id = ?1 ORDER BY member_id",
        )
        .bind(int(project.get())?);
        self.all(statement).await?.iter().map(allowance).collect()
    }

    async fn put_tracker_allowance(
        &mut self,
        project: ProjectId,
        allowance: &TokenAllowance,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_token_state (project_id, member_id, paused_until, pause_repeats, \
             rest_remaining, rest_reset_at, graphql_remaining, graphql_reset_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
             ON CONFLICT (project_id, member_id) DO UPDATE SET \
             paused_until = excluded.paused_until, pause_repeats = excluded.pause_repeats, \
             rest_remaining = excluded.rest_remaining, rest_reset_at = excluded.rest_reset_at, \
             graphql_remaining = excluded.graphql_remaining, \
             graphql_reset_at = excluded.graphql_reset_at",
        )
        .bind(int(project.get())?)
        .bind(int(allowance.member.get())?)
        .bind(opt_nanos(allowance.paused_until)?)
        .bind(i64::from(allowance.pause_repeats))
        .bind(allowance.rest.remaining.map(i64::from))
        .bind(opt_nanos(allowance.rest.reset_at)?)
        .bind(allowance.graphql.remaining.map(i64::from))
        .bind(opt_nanos(allowance.graphql.reset_at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn record_tracker_write(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_writes (project_id, member_id, written_at) VALUES (?1, ?2, ?3)",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(nanos(at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn tracker_writes_since(
        &mut self,
        project: ProjectId,
        member: MemberId,
        since: OffsetDateTime,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "SELECT count(*) AS writes FROM tracker_writes \
             WHERE project_id = ?1 AND member_id = ?2 AND written_at >= ?3",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(nanos(since)?);
        let row = self.one(statement).await?;
        Fields::of(&row, "tracker_writes").number("writes")
    }

    async fn prune_tracker_writes(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
    ) -> StoreResult<u64> {
        let statement =
            sqlx::query("DELETE FROM tracker_writes WHERE project_id = ?1 AND written_at < ?2")
                .bind(int(project.get())?)
                .bind(nanos(before)?);
        self.run(statement).await
    }

    async fn tracker_row(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Option<WrittenRow>> {
        let statement = sqlx::query(
            "SELECT item_id, board_column, fields, written_at, adopted FROM tracker_rows \
             WHERE project_id = ?1 AND item_id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(written)
            .transpose()
    }

    async fn put_tracker_row(&mut self, project: ProjectId, row: &WrittenRow) -> StoreResult<()> {
        let fields: Vec<(&str, Option<&str>)> = row
            .row
            .fields
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_deref()))
            .collect();
        let statement = sqlx::query(
            "INSERT INTO tracker_rows (project_id, item_id, board_column, fields, written_at, \
             adopted) VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
             ON CONFLICT (project_id, item_id) DO UPDATE SET \
             board_column = excluded.board_column, fields = excluded.fields, \
             written_at = excluded.written_at, adopted = excluded.adopted",
        )
        .bind(int(project.get())?)
        .bind(int(row.item.get())?)
        .bind(
            row.row
                .column
                .as_ref()
                .map(|column| column.as_str().to_owned()),
        )
        .bind(json(&fields)?)
        .bind(nanos(row.at)?)
        .bind(i64::from(row.adopted));
        self.run(statement).await?;
        Ok(())
    }

    async fn tracker_cursor(
        &mut self,
        project: ProjectId,
        source: &str,
    ) -> StoreResult<Option<String>> {
        let statement =
            sqlx::query("SELECT cursor FROM tracker_cursors WHERE project_id = ?1 AND source = ?2")
                .bind(int(project.get())?)
                .bind(source.to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| Fields::of(row, "tracker_cursors").text("cursor"))
            .transpose()
    }

    async fn put_tracker_cursor(
        &mut self,
        project: ProjectId,
        source: &str,
        cursor: &str,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_cursors (project_id, source, cursor, updated_at) \
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT (project_id, source) DO UPDATE SET \
             cursor = excluded.cursor, updated_at = excluded.updated_at",
        )
        .bind(int(project.get())?)
        .bind(source.to_owned())
        .bind(cursor.to_owned())
        .bind(nanos(at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn take_tracker_lease(
        &mut self,
        project: ProjectId,
        pass: TrackerPass,
        now: OffsetDateTime,
        until: OffsetDateTime,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "INSERT INTO tracker_passes (project_id, pass, leased_until, last_ended_at) \
             VALUES (?1, ?2, ?4, NULL) \
             ON CONFLICT (project_id, pass) DO UPDATE SET leased_until = excluded.leased_until \
             WHERE tracker_passes.leased_until IS NULL OR tracker_passes.leased_until <= ?3",
        )
        .bind(int(project.get())?)
        .bind(pass.key())
        .bind(nanos(now)?)
        .bind(nanos(until)?);
        Ok(self.run(statement).await? == 1)
    }

    async fn end_tracker_pass(
        &mut self,
        project: ProjectId,
        pass: TrackerPass,
        at: OffsetDateTime,
        stopped: Option<&PassStop>,
        unread: &[String],
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_passes (project_id, pass, leased_until, last_ended_at, stopped, \
             stopped_at, resume_at, unread) VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT (project_id, pass) DO UPDATE SET leased_until = NULL, \
             last_ended_at = excluded.last_ended_at, stopped = excluded.stopped, \
             stopped_at = excluded.stopped_at, resume_at = excluded.resume_at, \
             unread = excluded.unread",
        )
        .bind(int(project.get())?)
        .bind(pass.key())
        .bind(nanos(at)?)
        .bind(stopped.map(|stop| stop.reason.key()))
        .bind(opt_nanos(stopped.map(|stop| stop.at))?)
        .bind(stopped.and_then(|stop| stop.resume_at.clone()))
        .bind(json(unread)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn tracker_pass(
        &mut self,
        project: ProjectId,
        pass: TrackerPass,
    ) -> StoreResult<Option<PassRecord>> {
        let statement = sqlx::query(
            "SELECT leased_until, last_ended_at, stopped, stopped_at, resume_at, unread \
             FROM tracker_passes WHERE project_id = ?1 AND pass = ?2",
        )
        .bind(int(project.get())?)
        .bind(pass.key());
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| {
                let f = Fields::of(row, "tracker_passes");
                let stopped = match f.opt_text("stopped")? {
                    Some(key) => Some(PassStop {
                        reason: StopReason::of_key(&key).ok_or_else(|| f.bad("stopped", &key))?,
                        at: f.time("stopped_at")?,
                        resume_at: f.opt_text("resume_at")?,
                    }),
                    None => None,
                };
                Ok(PassRecord {
                    leased_until: f.opt_time("leased_until")?,
                    last_ended_at: f.opt_time("last_ended_at")?,
                    stopped,
                    unread: f.json("unread")?,
                })
            })
            .transpose()
    }
}
