//! When a notification is sent: how long a claimed send is held, how a failed send is retried, and
//! how many messages a channel takes in an hour.

use time::{Duration, OffsetDateTime};

/// How long a send claimed for sending is held before another pass may claim it again.
pub const SEND_LEASE: Duration = Duration::minutes(2);

/// How long a send waits after each transient failure in turn before it is tried again: the first
/// failure waits the first delay, and a failure after the last delay gives up.
pub const RETRY_AFTER: [Duration; 5] = [
    Duration::minutes(1),
    Duration::minutes(2),
    Duration::minutes(4),
    Duration::minutes(8),
    Duration::minutes(16),
];

/// How a send failed, as the channel answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SendFailureKind {
    /// The channel may take it later: a timeout, a refused connection, a rate limit, an error of
    /// its own.
    Transient,
    /// The channel refused it and would refuse it again.
    Permanent,
    /// The channel says the address itself no longer exists, or refuses this bot: a permanent
    /// failure that also breaks the member's channel.
    AddressGone,
}

impl SendFailureKind {
    /// Whether a send that failed so may be tried again.
    const fn retries(self) -> bool {
        match self {
            Self::Transient => true,
            Self::Permanent | Self::AddressGone => false,
        }
    }

    /// Whether the failure breaks the member's channel, so nothing more goes there until they set
    /// it again.
    pub const fn breaks_channel(self) -> bool {
        match self {
            Self::AddressGone => true,
            Self::Transient | Self::Permanent => false,
        }
    }
}

/// What becomes of a send after a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendNext {
    /// Try it again at this time.
    RetryAt(OffsetDateTime),
    /// Try it no more.
    GiveUp,
}

/// What becomes of a send at `now`, after its `attempts_made`-th failure (1 for the first) of this
/// kind: a transient one is tried again after the matching delay of [`RETRY_AFTER`] until those
/// are spent, and any other gives up at once.
pub fn after_failure(attempts_made: u32, kind: SendFailureKind, now: OffsetDateTime) -> SendNext {
    let delay = attempts_made
        .checked_sub(1)
        .and_then(|index| usize::try_from(index).ok())
        .and_then(|index| RETRY_AFTER.get(index))
        .filter(|_| kind.retries());
    delay.map_or(SendNext::GiveUp, |delay| SendNext::RetryAt(now + *delay))
}

/// The most messages a member's channel takes in any rolling hour.
pub const PER_HOUR: usize = 4;

/// The window [`PER_HOUR`] counts over.
const HOUR: Duration = Duration::hours(1);

/// Whether a member's channel takes its next message now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Batch {
    /// Send it now.
    SendNow,
    /// Hold it until then, when the oldest message of the window is an hour old.
    WaitUntil(OffsetDateTime),
}

/// Whether a member's channel takes a message at `now`, given when the messages already sent to
/// them on it were sent: it does while fewer than [`PER_HOUR`] were sent after `now` less an hour
/// and no later than `now`; otherwise the message waits until the oldest of those is an hour old.
pub fn decide_batch(sent_in_window: &[OffsetDateTime], now: OffsetDateTime) -> Batch {
    let since = now - HOUR;
    let window: Vec<OffsetDateTime> = sent_in_window
        .iter()
        .copied()
        .filter(|sent| since < *sent && *sent <= now)
        .collect();
    if window.len() < PER_HOUR {
        return Batch::SendNow;
    }
    window
        .into_iter()
        .min()
        .map_or(Batch::SendNow, |oldest| Batch::WaitUntil(oldest + HOUR))
}
