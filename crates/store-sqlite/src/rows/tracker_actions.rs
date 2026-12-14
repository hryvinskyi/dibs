//! The writes waiting to be made in the outside tracker, numbered in the order they were filed and
//! each changed only from the version it was read at.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{StoreResult, TrackerActionRows};
use yw_domain::ids::{ActionId, ItemId, MemberId, ProjectId};
use yw_domain::member::ExternalLogin;
use yw_domain::tracker::{Action, ActionPayload, ActionState, NewAction};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos, opt_nanos};

/// The columns of `tracker_actions` an action is read from by [`action`].
macro_rules! action_columns {
    () => {
        "id, item_id, author_id, kind, payload, login, state, attempts, not_before, last_error, \
         result, version, created_at, updated_at"
    };
}

fn action(row: &SqliteRow) -> StoreResult<Action> {
    let f = Fields::of(row, "tracker_actions");
    let payload: ActionPayload = f.json("payload")?;
    let kind = f.text("kind")?;
    if payload.kind().key() != kind {
        return Err(f.bad("kind", format!("{kind} beside a payload of another kind")));
    }
    let state = f.text("state")?;
    Ok(Action {
        id: ActionId(f.number("id")?),
        item: ItemId(f.number("item_id")?),
        author: f.opt_number("author_id")?.map(MemberId),
        payload,
        login: f.opt_parse("login", ExternalLogin::parse)?,
        state: ActionState::parse(&state).ok_or_else(|| f.bad("state", state))?,
        attempts: small(&f, "attempts")?,
        not_before: f.opt_time("not_before")?,
        last_error: f.opt_text("last_error")?,
        result: f.opt_text("result")?,
        version: small(&f, "version")?,
        created_at: f.time("created_at")?,
        updated_at: f.time("updated_at")?,
    })
}

/// A count kept in a column that holds no more than a `u32`.
fn small(f: &Fields<'_>, column: &str) -> StoreResult<u32> {
    let value = f.number(column)?;
    u32::try_from(value).map_err(|_| f.bad(column, value))
}

#[async_trait]
impl TrackerActionRows for SqliteTx {
    async fn insert_tracker_action(
        &mut self,
        project: ProjectId,
        action: &NewAction,
    ) -> StoreResult<ActionId> {
        let statement = sqlx::query(
            "INSERT INTO tracker_actions (project_id, item_id, author_id, kind, payload, login, \
             state, attempts, not_before, last_error, result, version, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, NULL, NULL, NULL, 1, ?8, ?8) \
             RETURNING id",
        )
        .bind(int(project.get())?)
        .bind(int(action.item.get())?)
        .bind(action.author.map(|member| int(member.get())).transpose()?)
        .bind(action.payload.kind().key())
        .bind(json(&action.payload)?)
        .bind(action.login.as_ref().map(|login| login.as_str().to_owned()))
        .bind(action.state().key())
        .bind(nanos(action.at)?);
        let row = self.one(statement).await?;
        Ok(ActionId(Fields::of(&row, "tracker_actions").number("id")?))
    }

    async fn tracker_action(
        &mut self,
        project: ProjectId,
        id: ActionId,
    ) -> StoreResult<Option<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 AND id = ?2"
        ))
        .bind(int(project.get())?)
        .bind(int(id.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(action)
            .transpose()
    }

    async fn tracker_actions_of(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 AND item_id = ?2 ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(int(item.get())?);
        self.all(statement).await?.iter().map(action).collect()
    }

    async fn unfinished_tracker_actions_by(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 AND author_id = ?2 \
             AND state NOT IN ('done', 'failed', 'blocked', 'cancelled') ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.all(statement).await?.iter().map(action).collect()
    }

    async fn unfinished_tracker_actions(&mut self, project: ProjectId) -> StoreResult<Vec<Action>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 \
             AND state NOT IN ('done', 'failed', 'blocked', 'cancelled') ORDER BY id"
        ))
        .bind(int(project.get())?);
        self.all(statement).await?.iter().map(action).collect()
    }

    async fn tracker_actions_in(
        &mut self,
        project: ProjectId,
        states: &[ActionState],
    ) -> StoreResult<Vec<Action>> {
        let keys: Vec<&str> = states.iter().map(|state| state.key()).collect();
        let statement = sqlx::query(concat!(
            "SELECT ",
            action_columns!(),
            " FROM tracker_actions WHERE project_id = ?1 \
             AND state IN (SELECT value FROM json_each(?2)) ORDER BY id"
        ))
        .bind(int(project.get())?)
        .bind(json(&keys)?);
        self.all(statement).await?.iter().map(action).collect()
    }

    async fn tracker_action_counts(
        &mut self,
        project: ProjectId,
    ) -> StoreResult<Vec<(ActionState, u64)>> {
        let statement = sqlx::query(
            "SELECT state, count(*) AS actions FROM tracker_actions WHERE project_id = ?1 \
             GROUP BY state ORDER BY state",
        )
        .bind(int(project.get())?);
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let f = Fields::of(row, "tracker_actions");
                let state = f.text("state")?;
                let parsed = ActionState::parse(&state).ok_or_else(|| f.bad("state", state))?;
                Ok((parsed, f.number("actions")?))
            })
            .collect()
    }

    async fn update_tracker_action(
        &mut self,
        project: ProjectId,
        action: &Action,
        read_at: u32,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "UPDATE tracker_actions SET item_id = ?4, author_id = ?5, kind = ?6, payload = ?7, \
             login = ?8, state = ?9, attempts = ?10, not_before = ?11, last_error = ?12, \
             result = ?13, version = ?14, created_at = ?15, updated_at = ?16 \
             WHERE project_id = ?1 AND id = ?2 AND version = ?3",
        )
        .bind(int(project.get())?)
        .bind(int(action.id.get())?)
        .bind(i64::from(read_at))
        .bind(int(action.item.get())?)
        .bind(action.author.map(|member| int(member.get())).transpose()?)
        .bind(action.payload.kind().key())
        .bind(json(&action.payload)?)
        .bind(action.login.as_ref().map(|login| login.as_str().to_owned()))
        .bind(action.state.key())
        .bind(i64::from(action.attempts))
        .bind(opt_nanos(action.not_before)?)
        .bind(action.last_error.clone())
        .bind(action.result.clone())
        .bind(i64::from(action.version))
        .bind(nanos(action.created_at)?)
        .bind(nanos(action.updated_at)?);
        Ok(self.run(statement).await? > 0)
    }
}
