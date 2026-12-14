//! How fast yw writes to the tracker: how often a write is tried, how long it waits after a miss
//! or a limit, how many writes one pass and one token make, and the order a pass takes them in.

use std::collections::VecDeque;

use time::Duration;

use crate::ids::{ActionId, MemberId};

/// The attempts a write gets before it fails for good.
pub const MOST_ATTEMPTS: u32 = 5;

/// The writes one pass makes at most, over every token.
pub const MOST_ACTIONS_A_PASS: usize = 40;

/// The writes one token makes in an hour at most, whatever made them; a token that made them
/// waits for a later pass. The tracker allows a person 500 writes of content an hour, and the
/// person behind the token writes under it too.
pub const MOST_WRITES_AN_HOUR: u32 = 400;

/// The window a token's writes are counted over.
pub const LEDGER_WINDOW: Duration = Duration::hours(1);

/// The points of the tracker's query interface a token must have left for its writes to go on.
pub const LOWEST_GRAPH_POINTS: u32 = 500;

/// What a token must have left of both its requests and its query points for a pass that reads
/// the tracker to go on reading: below it the pass stops, leaving the rest to the writes.
pub const LOWEST_READING_ALLOWANCE: u32 = 1000;

/// The time between two writes under one token.
pub const WRITE_SPACING: Duration = Duration::milliseconds(1500);

/// How long a pass holds its project; a hold older than this was left by a pass that stopped.
pub const PASS_HOLD: Duration = Duration::minutes(15);

/// The first wait after a missed write.
const FIRST_RETRY: Duration = Duration::seconds(30);

/// The longest wait after a missed write.
const LONGEST_RETRY: Duration = Duration::minutes(15);

/// The shortest pause after a burst limit, whatever wait it names.
const SHORTEST_BURST_PAUSE: Duration = Duration::minutes(2);

/// The longest pause after a limit.
const LONGEST_PAUSE: Duration = Duration::hours(1);

/// How many more writes a token makes now, having made `written` in the last
/// [`LEDGER_WINDOW`].
pub fn writes_left(written: u64) -> u64 {
    u64::from(MOST_WRITES_AN_HOUR).saturating_sub(written)
}

/// The wait before a write that missed `attempts` times is tried again: 30 seconds after the
/// first miss, doubling after each, never more than 15 minutes.
pub fn retry_wait(attempts: u32) -> Duration {
    doubled(FIRST_RETRY, attempts.saturating_sub(1), LONGEST_RETRY)
}

/// How long a token pauses after the tracker said it hit a limit, `repeats` pauses having come
/// in a row before: the wait the tracker named (two minutes when it named none, and at least two
/// minutes for a burst limit), doubled for each pause in a row, never more than an hour.
pub fn pause_wait(retry_after: Option<Duration>, secondary: bool, repeats: u32) -> Duration {
    let named = match retry_after {
        Some(wait) if secondary => wait.max(SHORTEST_BURST_PAUSE),
        Some(wait) => wait,
        None => SHORTEST_BURST_PAUSE,
    };
    doubled(named, repeats, LONGEST_PAUSE)
}

/// `base` doubled `times` times, never more than `most`.
fn doubled(base: Duration, times: u32, most: Duration) -> Duration {
    let mut wait = base;
    for _ in 0..times {
        if wait >= most {
            break;
        }
        wait = wait.saturating_mul(2);
    }
    wait.min(most)
}

/// An action a pass may take, with the member whose token writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// The action.
    pub action: ActionId,
    /// The member whose token writes it.
    pub token: MemberId,
    /// Whether it goes before every other: an opening nobody knows landed, found out first.
    pub first: bool,
}

/// The actions a pass takes, at most `most`: those that go first in their order, then one of each
/// token in turn, in the order the tokens first come up, so that no token's backlog starves
/// another's.
pub fn take_turns(queue: &[Waiting], most: usize) -> Vec<ActionId> {
    let mut taken: Vec<ActionId> = queue
        .iter()
        .filter(|waiting| waiting.first)
        .map(|waiting| waiting.action)
        .collect();
    let mut tokens: Vec<(MemberId, VecDeque<ActionId>)> = Vec::new();
    for waiting in queue.iter().filter(|waiting| !waiting.first) {
        match tokens.iter_mut().find(|(token, _)| *token == waiting.token) {
            Some((_, actions)) => actions.push_back(waiting.action),
            None => tokens.push((waiting.token, VecDeque::from([waiting.action]))),
        }
    }
    while tokens.iter().any(|(_, actions)| !actions.is_empty()) {
        for (_, actions) in &mut tokens {
            taken.extend(actions.pop_front());
        }
    }
    taken.truncate(most);
    taken
}
