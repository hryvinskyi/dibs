//! What `dibs_notify` takes: one action on the caller's outside channels.

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

use dibs_domain::notify::ChannelKind;

use super::invalid;
use crate::failure::Failure;

/// `dibs_notify`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotifyInput {
    /// `list` shows each kind of channel and where yours stands; `set` sets one (give `channel`,
    /// and `address` for Slack and email); `confirm` confirms the channel a code was sent to (give
    /// `code`); `remove` removes one (give `channel`).
    pub action: String,
    /// `slack`, `telegram` or `email`.
    pub channel: Option<String>,
    /// For Slack, your person's Slack member id; for email, their address. Telegram takes none.
    /// Your person gives it: never guess one.
    pub address: Option<String>,
    /// For `confirm`: the code dibs sent to the channel, which your person reads there.
    pub code: Option<String>,
}

/// What `dibs_notify` was asked to do, once read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifyRequest {
    /// Show each kind of channel.
    List,
    /// Set the channel of a kind.
    Set {
        /// The kind.
        kind: ChannelKind,
        /// Where, for a kind that takes an address.
        address: Option<String>,
    },
    /// Confirm the pending channel a code belongs to.
    Confirm {
        /// The code.
        code: String,
    },
    /// Remove the channel of a kind.
    Remove {
        /// The kind.
        kind: ChannelKind,
    },
}

impl NotifyInput {
    /// The request it makes.
    ///
    /// # Errors
    /// A [`Failure`] naming the field at fault: an unknown action, a channel that is missing or
    /// none of the kinds, a missing code.
    pub fn request(&self) -> Result<NotifyRequest, Failure> {
        match self.action.trim() {
            "list" => Ok(NotifyRequest::List),
            "set" => Ok(NotifyRequest::Set {
                kind: self.kind()?,
                address: text(self.address.as_deref()).map(str::to_owned),
            }),
            "confirm" => text(self.code.as_deref())
                .map(|code| NotifyRequest::Confirm {
                    code: code.to_owned(),
                })
                .ok_or_else(|| invalid("code", "give the code dibs sent to the channel")),
            "remove" => Ok(NotifyRequest::Remove { kind: self.kind()? }),
            _ => Err(invalid(
                "action",
                "an action is list, set, confirm or remove",
            )),
        }
    }

    fn kind(&self) -> Result<ChannelKind, Failure> {
        let given = text(self.channel.as_deref())
            .ok_or_else(|| invalid("channel", "name the channel: slack, telegram or email"))?;
        ChannelKind::parse(given).map_err(|error| invalid("channel", &error.to_string()))
    }
}

/// The text without its surrounding blanks, or nothing when none is left.
fn text(given: Option<&str>) -> Option<&str> {
    given.map(str::trim).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests;
