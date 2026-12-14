//! What `yw_tracker_token` takes: one action on the caller's own GitHub token. No action stores a
//! token, and no field carries one: a token never passes through a model. And what `yw_tracker`
//! takes: a look at where the project's writes to GitHub stand, or an admin's say over one.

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

/// `yw_tracker`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackerInput {
    /// `status` shows where the project's writes to GitHub stand; `retry` queues the blocked or
    /// failed write `id` again; `cancel` drops the write `id` so it is never made.
    pub action: String,
    /// The write's id, as `status` lists it; for `retry` and `cancel`.
    #[serde(default)]
    pub id: Option<u64>,
}

/// What `yw_tracker` was asked to do, once read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackerRequest {
    /// Show where the writes stand.
    Status,
    /// Queue this write again.
    Retry(u64),
    /// Drop this write.
    Cancel(u64),
}

impl TrackerInput {
    /// The request it makes.
    ///
    /// # Errors
    /// A [`Failure`] for an action that is none of the three, or a `retry` or `cancel` naming no
    /// write.
    pub fn request(&self) -> Result<TrackerRequest, Failure> {
        let id = || {
            self.id
                .ok_or_else(|| invalid("id", "give the id of the write, as status lists it"))
        };
        match self.action.trim() {
            "status" => Ok(TrackerRequest::Status),
            "retry" => id().map(TrackerRequest::Retry),
            "cancel" => id().map(TrackerRequest::Cancel),
            _ => Err(invalid("action", "an action is status, retry or cancel")),
        }
    }
}

#[cfg(test)]
mod tests;
