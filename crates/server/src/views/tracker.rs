//! A member's token for the outside tracker as the routes answer it: where it stands, whom it signs
//! in as and its scopes, never the token.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::use_cases::{TokenLine, TokenState, TokenStatus};
use yw_domain::handle::Handle;
use yw_domain::member::ExternalLogin;

/// The caller's token.
#[derive(Debug, Serialize)]
pub struct TokenStatusView {
    /// `none`, `usable`, `refused` or `set_again`.
    pub state: &'static str,
    /// The GitHub login it signs in as.
    pub login: Option<ExternalLogin>,
    /// Its scopes as GitHub reported them; null when it reports none.
    pub scopes: Option<Vec<String>>,
    /// When it was set.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub set_at: Option<OffsetDateTime>,
    /// When it was last used, at most a minute late.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub last_used_at: Option<OffsetDateTime>,
    /// When it was found not usable.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    pub refused_at: Option<OffsetDateTime>,
    /// Why: `refused`, `missing_permission` or `unreadable`.
    pub refused_reason: Option<&'static str>,
}

impl TokenStatusView {
    /// The view of a status.
    pub fn of(status: TokenStatus) -> Self {
        Self {
            state: status.state.key(),
            login: status.login,
            scopes: status.scopes,
            set_at: status.set_at,
            last_used_at: status.last_used_at,
            refused_at: status.refused.map(|refusal| refusal.at),
            refused_reason: status.refused.map(|refusal| refusal.reason.key()),
        }
    }
}

/// One member's token, as an admin sees it.
#[derive(Debug, Serialize)]
pub struct TokenLineView {
    /// The member.
    pub handle: Handle,
    /// The GitHub login their token signs in as.
    pub login: Option<ExternalLogin>,
    /// `none`, `usable`, `refused` or `set_again`.
    pub state: &'static str,
    /// Whether yw can act with it now.
    pub usable: bool,
}

impl TokenLineView {
    /// The view of a line.
    pub fn of(line: TokenLine) -> Self {
        Self {
            handle: line.handle,
            login: line.login,
            state: line.state.key(),
            usable: line.state == TokenState::Usable,
        }
    }
}
