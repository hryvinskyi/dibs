//! What is left of a token's allowance with the tracker, and the pause yw keeps after the tracker
//! asked it to slow down.

use time::{Duration, OffsetDateTime};

use super::pacing::{LOWEST_GRAPH_POINTS, LOWEST_READING_ALLOWANCE, pause_wait};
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

    /// The token after the tracker said, at `at`, that it hit a limit, naming `retry_after` if
    /// it named a wait, `secondary` for a burst limit: paused for the wait [`pause_wait`] gives,
    /// one more pause in a row.
    pub fn paused(
        &self,
        at: OffsetDateTime,
        retry_after: Option<Duration>,
        secondary: bool,
    ) -> Self {
        Self {
            paused_until: Some(at + pause_wait(retry_after, secondary, self.pause_repeats)),
            pause_repeats: self.pause_repeats.saturating_add(1),
            ..self.clone()
        }
    }

    /// The token after a call under it was answered, saying what is left of each allowance it
    /// spoke of: no longer paused, its run of pauses over.
    pub fn answered(
        &self,
        rest_remaining: Option<u32>,
        graphql_remaining: Option<u32>,
        reset_at: Option<OffsetDateTime>,
    ) -> Self {
        Self {
            member: self.member,
            paused_until: None,
            pause_repeats: 0,
            rest_remaining: rest_remaining.or(self.rest_remaining),
            graphql_remaining: graphql_remaining.or(self.graphql_remaining),
            reset_at: reset_at.or(self.reset_at),
        }
    }

    /// Whether the token has too few query points left at `now` for its writes to go on: fewer
    /// than [`LOWEST_GRAPH_POINTS`], and the allowance not started again since.
    pub fn graphql_low(&self, now: OffsetDateTime) -> bool {
        self.graphql_remaining
            .is_some_and(|left| left < LOWEST_GRAPH_POINTS)
            && self.reset_at.is_none_or(|reset| now < reset)
    }

    /// Whether the token has too little left at `now` to go on reading the tracker: fewer than
    /// [`LOWEST_READING_ALLOWANCE`] requests or query points, and the allowance not started
    /// again since.
    pub fn reading_low(&self, now: OffsetDateTime) -> bool {
        let low = |left: Option<u32>| left.is_some_and(|left| left < LOWEST_READING_ALLOWANCE);
        (low(self.rest_remaining) || low(self.graphql_remaining))
            && self.reset_at.is_none_or(|reset| now < reset)
    }
}
