//! The members' tracker tokens of the in-memory store: one per member, a login stored by one
//! member of a project at most, its case aside.

use std::collections::BTreeMap;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::member::ExternalLogin;

use super::MemoryTx;
use crate::ports::{
    StoreError, StoreResult, StoredTrackerToken, TokenRefusal, TokenStamp, TrackerTokenRows,
};

/// Every project's tokens.
#[derive(Debug, Clone, Default)]
pub(super) struct TrackerTokenState {
    tokens: BTreeMap<(ProjectId, MemberId), StoredTrackerToken>,
}

impl TrackerTokenState {
    /// The member every token belongs to.
    pub(super) fn members(&self) -> impl Iterator<Item = (ProjectId, MemberId)> + '_ {
        self.tokens.keys().copied()
    }

    /// Stores every token `from` holds for `left` as one of `into`, sealed as it is.
    pub(super) fn copy_from(&mut self, from: &Self, left: ProjectId, into: ProjectId) {
        for token in from.of(left) {
            self.tokens.insert((into, token.member), token.clone());
        }
    }

    fn of(&self, project: ProjectId) -> impl Iterator<Item = &StoredTrackerToken> + '_ {
        self.tokens
            .iter()
            .filter(move |((p, _), _)| *p == project)
            .map(|(_, token)| token)
    }

    fn holder(&self, project: ProjectId, login: &ExternalLogin) -> Option<MemberId> {
        self.tokens
            .iter()
            .find(|((p, _), token)| {
                *p == project && token.login.as_str().eq_ignore_ascii_case(login.as_str())
            })
            .map(|((_, member), _)| *member)
    }
}

#[async_trait]
impl TrackerTokenRows for MemoryTx {
    async fn put_tracker_token(
        &mut self,
        project: ProjectId,
        token: &StoredTrackerToken,
    ) -> StoreResult<()> {
        let state = &mut self.work.tracker_tokens;
        if state
            .holder(project, &token.login)
            .is_some_and(|holder| holder != token.member)
        {
            return Err(StoreError::Duplicate);
        }
        state.tokens.insert((project, token.member), token.clone());
        Ok(())
    }

    async fn tracker_token(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Option<StoredTrackerToken>> {
        Ok(self
            .work
            .tracker_tokens
            .tokens
            .get(&(project, member))
            .cloned())
    }

    async fn tracker_tokens(&mut self, project: ProjectId) -> StoreResult<Vec<StoredTrackerToken>> {
        Ok(self.work.tracker_tokens.of(project).cloned().collect())
    }

    async fn tracker_token_holder(
        &mut self,
        project: ProjectId,
        login: &ExternalLogin,
    ) -> StoreResult<Option<MemberId>> {
        Ok(self.work.tracker_tokens.holder(project, login))
    }

    async fn mark_tracker_token_used(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()> {
        if let Some(token) = self.work.tracker_tokens.tokens.get_mut(&(project, member)) {
            token.last_used_at = Some(at);
        }
        Ok(())
    }

    async fn mark_tracker_token_refused(
        &mut self,
        project: ProjectId,
        member: MemberId,
        used: &TokenStamp,
        refusal: &TokenRefusal,
    ) -> StoreResult<bool> {
        match self.work.tracker_tokens.tokens.get_mut(&(project, member)) {
            Some(token) if token.refused.is_none() && token.sealed.nonce == used.nonce() => {
                token.refused = Some(*refusal);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    async fn delete_tracker_token(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<bool> {
        Ok(self
            .work
            .tracker_tokens
            .tokens
            .remove(&(project, member))
            .is_some())
    }
}
