//! A member's token for the outside tracker as the routes answer it: where it stands, whom it signs
//! in as and its scopes, never the token; and an item's issue there.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::use_cases::{IssueState, TokenLine, TokenState, TokenStatus};
use yw_domain::handle::Handle;
use yw_domain::item::ExternalRef;
use yw_domain::member::ExternalLogin;
use yw_domain::tracker::issue_number;

/// An item's issue in the tracker: `{ "ref": "gh:acme/widgets#12", "number": 12 }`, or
/// `"pending"` while its opening is under way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum IssueView {
    /// The issue.
    Opened {
        /// Its reference, which the item now carries.
        #[serde(rename = "ref")]
        reference: ExternalRef,
        /// Its number.
        number: Option<u64>,
    },
    /// Its opening is under way; the issue follows.
    Pending(PendingWord),
}

/// The word an issue under way is answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingWord {
    /// `pending`.
    Pending,
}

impl IssueView {
    /// The view of the issue `reference` names.
    pub fn opened(reference: &ExternalRef) -> Self {
        Self::Opened {
            reference: reference.clone(),
            number: issue_number(reference).map(|number| number.get()),
        }
    }

    /// The view of where an item's issue stands.
    pub fn of(state: &IssueState) -> Self {
        match state {
            IssueState::Opened(reference) => Self::opened(reference),
            IssueState::Pending => Self::Pending(PendingWord::Pending),
        }
    }
}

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
