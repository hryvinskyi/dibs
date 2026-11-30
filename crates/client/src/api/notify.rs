//! The requests and answers of the routes of a member's own outside channels.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// `GET /v1/me/notify`'s answer: every kind of channel, ordered by kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyChannels {
    /// One line for each kind the server offers and each kind the member has a channel of.
    pub channels: Vec<NotifyChannel>,
}

/// One kind of channel in the member's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyChannel {
    /// The kind: `slack`, `telegram` or `email`.
    pub kind: String,
    /// Whether the server can tell anyone through it now.
    pub offered: bool,
    /// The address; absent while a chat waits to be linked, and when there is no channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// `none`, `pending`, `confirmed` or `broken`.
    pub state: String,
    /// When the code of a pending channel stops being valid; absent in every other state.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub expires_at: Option<OffsetDateTime>,
}

/// `PUT /v1/me/notify/{kind}`'s body: where the channel is. A Telegram chat is linked through the
/// bot, so it names none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetChannel {
    /// A Slack member id or an email address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

/// `PUT /v1/me/notify/{kind}`'s answer: the channel waits for its code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetChannelAnswer {
    /// Always `pending`.
    pub state: String,
    /// When the code stops being valid.
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    /// The code the member sends the bot; absent when the code went to the address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The bot to send the code to; absent when the code went to the address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
}

/// `POST /v1/me/notify/confirm`'s body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfirmChannel {
    /// The code the channel was sent.
    pub code: String,
}

/// `POST /v1/me/notify/confirm`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmAnswer {
    /// The kind that was confirmed.
    pub kind: String,
    /// Always `confirmed`.
    pub state: String,
}
