//! The member's token for the outside tracker, as sent and as its status is read. The token itself
//! is sent once, as plain text, and never read back.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use zeroize::Zeroizing;

use yw_domain::handle::Handle;
use yw_domain::member::ExternalLogin;

/// The token `PUT /v1/tracker/token` sends: the text given, without the blanks around it. It never
/// prints — `Debug` shows `***` — and its memory is wiped when it is dropped.
pub struct TrackerSecret(Zeroizing<String>);

impl TrackerSecret {
    /// The token `text` holds, once the blanks around it are taken off; `None` when nothing is
    /// left.
    pub fn parse(text: &str) -> Option<Self> {
        let token = text.trim();
        (!token.is_empty()).then(|| Self(Zeroizing::new(token.to_owned())))
    }

    /// The token's text, for the body of the request that sends it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for TrackerSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TrackerSecret(***)")
    }
}

/// Where the member's token stands: never the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTokenStatus {
    /// `none`, `usable`, `refused` or `set_again`.
    pub state: String,
    /// The GitHub login it signs in as.
    pub login: Option<ExternalLogin>,
    /// Its scopes as GitHub reported them; `None` when it reports none.
    pub scopes: Option<Vec<String>>,
    /// When it was set.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub set_at: Option<OffsetDateTime>,
    /// When it was last used.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
    /// When it was found not usable.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub refused_at: Option<OffsetDateTime>,
    /// Why: `refused`, `missing_permission` or `unreadable`.
    pub refused_reason: Option<String>,
}

/// The answer of `PUT` and `GET /v1/tracker/token`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTokenAnswer {
    /// Where the token stands.
    pub token: TrackerTokenStatus,
}

/// The answer of `DELETE /v1/tracker/token`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTokenCleared {
    /// Whether there was a token.
    pub removed: bool,
}

/// One member's token, as an admin sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTokenLine {
    /// The member.
    pub handle: Handle,
    /// The GitHub login their token signs in as.
    pub login: Option<ExternalLogin>,
    /// `none`, `usable`, `refused` or `set_again`.
    pub state: String,
    /// Whether yw can act with it now.
    pub usable: bool,
}

/// The answer of `GET /v1/tracker/tokens`: every person of the project, by handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTokens {
    /// One line for each.
    pub members: Vec<TrackerTokenLine>,
}

#[cfg(test)]
mod tests;
