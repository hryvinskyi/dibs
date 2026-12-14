//! What `yw_tracker_token` takes: one action on the caller's own GitHub token. No action stores a
//! token, and no field carries one: a token never passes through a model.

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

use super::invalid;
use crate::failure::Failure;

/// `yw_tracker_token`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackerTokenInput {
    /// `status` shows whose your person's stored token is, its scopes and whether yw can use it;
    /// `clear` deletes it.
    pub action: String,
}

/// What `yw_tracker_token` was asked to do, once read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackerTokenRequest {
    /// Show where the token stands.
    Status,
    /// Delete the token.
    Clear,
}

impl TrackerTokenInput {
    /// The request it makes.
    ///
    /// # Errors
    /// A [`Failure`] for an action that is neither, naming the command that stores a token.
    pub fn request(&self) -> Result<TrackerTokenRequest, Failure> {
        match self.action.trim() {
            "status" => Ok(TrackerTokenRequest::Status),
            "clear" => Ok(TrackerTokenRequest::Clear),
            _ => Err(invalid(
                "action",
                "an action is status or clear; your person stores a token themself, with yw tracker token set in their terminal",
            )),
        }
    }
}

#[cfg(test)]
mod tests;
