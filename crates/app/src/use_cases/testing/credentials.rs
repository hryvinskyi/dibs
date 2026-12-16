//! Credentials made up for a pass, for the tests of what it does while a token goes.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::member::ExternalLogin;

use crate::ports::{CredentialsError, RefusedReason, TokenStamp, TrackerCredentials, UsableToken};
use crate::tracker_token::TrackerToken;

/// Credentials under which every member's usable token is the one of the number its function
/// answers whenever they are asked for, and none when it answers none; they fail when it fails.
pub(crate) struct MadeUpTokens<F>(pub(crate) F);

/// The text of the token of this number.
pub(crate) fn made_up_token(number: u8) -> String {
    format!("made-up-token-{number}")
}

#[async_trait]
impl<F: Fn() -> Result<Option<u8>, CredentialsError> + Send + Sync> TrackerCredentials
    for MadeUpTokens<F>
{
    async fn usable_token(
        &self,
        _: ProjectId,
        _: MemberId,
    ) -> Result<Option<UsableToken>, CredentialsError> {
        Ok((self.0)()?.map(|number| UsableToken {
            token: TrackerToken::parse(&made_up_token(number)).unwrap(),
            stamp: TokenStamp::from_nonce(vec![number; 24]),
        }))
    }

    async fn login_of(
        &self,
        _: ProjectId,
        _: MemberId,
    ) -> Result<Option<ExternalLogin>, CredentialsError> {
        Ok(None)
    }

    async fn mark_token_refused(
        &self,
        _: ProjectId,
        _: MemberId,
        _: &TokenStamp,
        _: OffsetDateTime,
        _: RefusedReason,
    ) -> Result<(), CredentialsError> {
        Ok(())
    }

    async fn mark_used(
        &self,
        _: ProjectId,
        _: MemberId,
        _: OffsetDateTime,
    ) -> Result<(), CredentialsError> {
        Ok(())
    }
}
