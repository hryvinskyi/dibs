//! The members' sealed tokens for the outside tracker.

use async_trait::async_trait;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{
    KeyId, RefusedReason, SealedToken, StoreResult, StoredTrackerToken, TokenRefusal, TokenStamp,
    TrackerTokenRows,
};
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::member::ExternalLogin;

use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos};

/// The columns of `tracker_tokens` a token is read from by [`token`].
macro_rules! token_columns {
    () => {
        "member_id, key_id, nonce, ciphertext, login, scopes, set_at, last_used_at, refused_at, \
         refused_reason"
    };
}

fn bytes(row: &SqliteRow, column: &str) -> StoreResult<Vec<u8>> {
    row.try_get(column)
        .map_err(|error| Fields::of(row, "tracker_tokens").bad(column, error))
}

fn token(row: &SqliteRow) -> StoreResult<StoredTrackerToken> {
    let f = Fields::of(row, "tracker_tokens");
    let key: [u8; 8] = bytes(row, "key_id")?
        .as_slice()
        .try_into()
        .map_err(|_| f.bad("key_id", "a length other than eight bytes"))?;
    let scopes = f
        .opt_text("scopes")?
        .map(|text| serde_json::from_str::<Vec<String>>(&text))
        .transpose()
        .map_err(|error| f.bad("scopes", error))?;
    let refused = match (f.opt_time("refused_at")?, f.opt_text("refused_reason")?) {
        (Some(at), Some(reason)) => Some(TokenRefusal {
            at,
            reason: RefusedReason::from_key(&reason)
                .ok_or_else(|| f.bad("refused_reason", reason))?,
        }),
        (None, None) => None,
        _ => return Err(f.bad("refused_at", "a refusal without its time or its reason")),
    };
    Ok(StoredTrackerToken {
        member: MemberId(f.number("member_id")?),
        sealed: SealedToken {
            key: KeyId::from_bytes(key),
            nonce: bytes(row, "nonce")?,
            ciphertext: bytes(row, "ciphertext")?,
        },
        login: f.parse("login", ExternalLogin::parse)?,
        scopes,
        set_at: f.time("set_at")?,
        last_used_at: f.opt_time("last_used_at")?,
        refused,
    })
}

#[async_trait]
impl TrackerTokenRows for SqliteTx {
    async fn put_tracker_token(
        &mut self,
        project: ProjectId,
        token: &StoredTrackerToken,
    ) -> StoreResult<()> {
        let scopes = token.scopes.as_ref().map(json).transpose()?;
        let statement = sqlx::query(
            "INSERT INTO tracker_tokens (project_id, member_id, key_id, nonce, ciphertext, login, \
             scopes, set_at, last_used_at, refused_at, refused_reason) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) \
             ON CONFLICT (project_id, member_id) DO UPDATE SET key_id = excluded.key_id, \
             nonce = excluded.nonce, ciphertext = excluded.ciphertext, login = excluded.login, \
             scopes = excluded.scopes, set_at = excluded.set_at, \
             last_used_at = excluded.last_used_at, refused_at = excluded.refused_at, \
             refused_reason = excluded.refused_reason",
        )
        .bind(int(project.get())?)
        .bind(int(token.member.get())?)
        .bind(token.sealed.key.as_bytes().to_vec())
        .bind(token.sealed.nonce.clone())
        .bind(token.sealed.ciphertext.clone())
        .bind(token.login.as_str().to_owned())
        .bind(scopes)
        .bind(nanos(token.set_at)?)
        .bind(token.last_used_at.map(nanos).transpose()?)
        .bind(token.refused.map(|refusal| nanos(refusal.at)).transpose()?)
        .bind(token.refused.map(|refusal| refusal.reason.key()));
        self.run(statement).await?;
        Ok(())
    }

    async fn tracker_token(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Option<StoredTrackerToken>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            token_columns!(),
            " FROM tracker_tokens WHERE project_id = ?1 AND member_id = ?2"
        ))
        .bind(int(project.get())?)
        .bind(int(member.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(token)
            .transpose()
    }

    async fn tracker_tokens(&mut self, project: ProjectId) -> StoreResult<Vec<StoredTrackerToken>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            token_columns!(),
            " FROM tracker_tokens WHERE project_id = ?1 ORDER BY member_id"
        ))
        .bind(int(project.get())?);
        self.all(statement).await?.iter().map(token).collect()
    }

    async fn tracker_token_holder(
        &mut self,
        project: ProjectId,
        login: &ExternalLogin,
    ) -> StoreResult<Option<MemberId>> {
        let statement = sqlx::query(
            "SELECT member_id FROM tracker_tokens WHERE project_id = ?1 AND login = ?2",
        )
        .bind(int(project.get())?)
        .bind(login.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| {
                Fields::of(row, "tracker_tokens")
                    .number("member_id")
                    .map(MemberId)
            })
            .transpose()
    }

    async fn mark_tracker_token_used(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "UPDATE tracker_tokens SET last_used_at = ?3 WHERE project_id = ?1 AND member_id = ?2",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(nanos(at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn mark_tracker_token_refused(
        &mut self,
        project: ProjectId,
        member: MemberId,
        used: &TokenStamp,
        refusal: &TokenRefusal,
    ) -> StoreResult<bool> {
        let statement = sqlx::query(
            "UPDATE tracker_tokens SET refused_at = ?3, refused_reason = ?4 \
             WHERE project_id = ?1 AND member_id = ?2 AND nonce = ?5 AND refused_at IS NULL",
        )
        .bind(int(project.get())?)
        .bind(int(member.get())?)
        .bind(nanos(refusal.at)?)
        .bind(refusal.reason.key())
        .bind(used.nonce().to_vec());
        Ok(self.run(statement).await? > 0)
    }

    async fn delete_tracker_token(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<bool> {
        let statement =
            sqlx::query("DELETE FROM tracker_tokens WHERE project_id = ?1 AND member_id = ?2")
                .bind(int(project.get())?)
                .bind(int(member.get())?);
        Ok(self.run(statement).await? > 0)
    }
}
