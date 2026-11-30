//! A member's outside channels as the routes answer them: each kind the server offers or the
//! member has, where it stands, and what setting one handed out. A code is shown only where the
//! member must type it somewhere else; a code sent to an address is never in an answer.

use serde::Serialize;
use time::OffsetDateTime;

use dibs_app::use_cases::{ChannelSet, ChannelStanding, ChannelView};
use dibs_domain::notify::ChannelKind;

/// One kind of channel in the caller's list.
#[derive(Debug, Serialize)]
pub struct ChannelLineView {
    /// The kind.
    pub kind: ChannelKind,
    /// Whether the server can tell anyone through it now.
    pub offered: bool,
    /// The address; absent while a chat waits to be linked, and when there is no channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// `none`, `pending`, `confirmed` or `broken`.
    pub state: &'static str,
    /// When the code of a pending channel stops being valid; absent in every other state.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "time::serde::rfc3339::option::serialize"
    )]
    pub expires_at: Option<OffsetDateTime>,
}

impl ChannelLineView {
    /// The view of one kind of the caller's channels.
    pub fn of(view: ChannelView) -> Self {
        let (state, address, expires_at) = match view.standing {
            None => ("none", None, None),
            Some(ChannelStanding::Pending {
                address,
                expires_at,
            }) => ("pending", address, Some(expires_at)),
            Some(ChannelStanding::Confirmed { address, .. }) => ("confirmed", Some(address), None),
            Some(ChannelStanding::Broken { address, .. }) => ("broken", Some(address), None),
        };
        Self {
            kind: view.kind,
            offered: view.offered,
            address: address.map(|address| address.as_str().to_owned()),
            state,
            expires_at,
        }
    }
}

/// A channel just set: it waits for its code.
#[derive(Debug, Serialize)]
pub struct ChannelSetView {
    /// Always `pending`.
    pub state: &'static str,
    /// When the code stops being valid.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub expires_at: OffsetDateTime,
    /// The code the member sends the bot; absent when the code went to the address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The bot to send the code to; absent when the code went to the address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
}

impl ChannelSetView {
    /// The view of what setting a channel handed out.
    pub fn of(set: ChannelSet) -> Self {
        match set {
            ChannelSet::CodeSent { expires_at, .. } => Self {
                state: "pending",
                expires_at,
                code: None,
                bot: None,
            },
            ChannelSet::LinkCode {
                code,
                bot_name,
                expires_at,
            } => Self {
                state: "pending",
                expires_at,
                code: Some(code.expose().to_owned()),
                bot: Some(bot_name),
            },
        }
    }
}
