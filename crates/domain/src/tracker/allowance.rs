//! What is left of a token's allowance with the tracker, and the pause yw keeps after the tracker
//! asked it to slow down.

use time::OffsetDateTime;

use crate::ids::MemberId;

/// A member's token as the tracker last answered it: whether yw pauses before calling under it
/// again, how often a pause was repeated in a row, and the requests the tracker said were left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenAllowance {
    /// The member whose token it is.
    pub member: MemberId,
    /// The instant before which nothing is sent under the token, if it is paused.
    pub paused_until: Option<OffsetDateTime>,
    /// How many pauses came one after another without a call landing between them.
    pub pause_repeats: u32,
    /// The requests the tracker's main interface said were left, if it said.
    pub rest_remaining: Option<u32>,
    /// The points the tracker's query interface said were left, if it said.
    pub graphql_remaining: Option<u32>,
    /// When the tracker said its allowance starts again, if it said.
    pub reset_at: Option<OffsetDateTime>,
}

impl TokenAllowance {
    /// A token nothing is known of yet: not paused.
    pub const fn fresh(member: MemberId) -> Self {
        Self {
            member,
            paused_until: None,
            pause_repeats: 0,
            rest_remaining: None,
            graphql_remaining: None,
            reset_at: None,
        }
    }

    /// The instant the token's pause ends, while it is paused at `now`.
    pub fn paused_at(&self, now: OffsetDateTime) -> Option<OffsetDateTime> {
        self.paused_until.filter(|until| now < *until)
    }
}
