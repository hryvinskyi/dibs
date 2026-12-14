//! What is left of a token's allowance with the tracker, and the pause yw keeps after the tracker
//! asked it to slow down.

use time::{Duration, OffsetDateTime};

use super::pacing::{LOWEST_GRAPH_POINTS, LOWEST_READING_ALLOWANCE, pause_wait};
use crate::ids::MemberId;

/// What one of the tracker's interfaces said is left of its allowance: requests for the main
/// interface, points for the query one, each counted and started again on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AllowanceLeft {
    /// What it said is left, if it said.
    pub remaining: Option<u32>,
    /// When it said this allowance starts again, if it said.
    pub reset_at: Option<OffsetDateTime>,
}

impl AllowanceLeft {
    /// An allowance nothing was said of.
    pub const UNSAID: Self = Self {
        remaining: None,
        reset_at: None,
    };

    /// This allowance once `answer` spoke of it: what the answer said, and what was known before
    /// where it said nothing.
    #[must_use]
    pub fn answered(self, answer: Self) -> Self {
        Self {
            remaining: answer.remaining.or(self.remaining),
            reset_at: answer.reset_at.or(self.reset_at),
        }
    }

    /// Whether fewer than `floor` are left at `now`, and the allowance has not started again
    /// since.
    #[must_use]
    pub fn below(self, floor: u32, now: OffsetDateTime) -> bool {
        self.remaining.is_some_and(|left| left < floor)
            && self.reset_at.is_none_or(|reset| now < reset)
    }
}

/// A member's token as the tracker last answered it: whether yw pauses before calling under it
/// again, how often a pause was repeated in a row, and what each interface said was left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenAllowance {
    /// The member whose token it is.
    pub member: MemberId,
    /// The instant before which nothing is sent under the token, if it is paused.
    pub paused_until: Option<OffsetDateTime>,
    /// How many pauses came one after another without a call landing between them.
    pub pause_repeats: u32,
    /// What the tracker's main interface said is left of its requests.
    pub rest: AllowanceLeft,
    /// What the tracker's query interface said is left of its points.
    pub graphql: AllowanceLeft,
}

impl TokenAllowance {
    /// A token nothing is known of yet: not paused.
    pub const fn fresh(member: MemberId) -> Self {
        Self {
            member,
            paused_until: None,
            pause_repeats: 0,
            rest: AllowanceLeft::UNSAID,
            graphql: AllowanceLeft::UNSAID,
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

    /// The token after a call under it was answered, saying what is left of the allowance of
    /// the interface it spent: no longer paused, its run of pauses over. An answer changes only
    /// the allowance it spoke of.
    pub fn answered(&self, rest: AllowanceLeft, graphql: AllowanceLeft) -> Self {
        Self {
            member: self.member,
            paused_until: None,
            pause_repeats: 0,
            rest: self.rest.answered(rest),
            graphql: self.graphql.answered(graphql),
        }
    }

    /// Whether the token has too few query points left at `now` for its writes to go on: fewer
    /// than [`LOWEST_GRAPH_POINTS`], and the query allowance not started again since.
    pub fn graphql_low(&self, now: OffsetDateTime) -> bool {
        self.graphql.below(LOWEST_GRAPH_POINTS, now)
    }

    /// Whether the token has too little left at `now` to go on reading the tracker: fewer than
    /// [`LOWEST_READING_ALLOWANCE`] requests or query points, in an allowance that has not
    /// started again since.
    pub fn reading_low(&self, now: OffsetDateTime) -> bool {
        self.rest.below(LOWEST_READING_ALLOWANCE, now)
            || self.graphql.below(LOWEST_READING_ALLOWANCE, now)
    }
}
