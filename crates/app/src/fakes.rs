//! In-memory implementations of every port, for tests of this crate and of the crates that drive its
//! use cases. They behave as the real adapters promise to: the store runs one transaction at a time,
//! keeps nothing of one that did not commit and refuses to commit records that refer to missing
//! ones, ids are never reused and stay within the range the id port allows, equal secrets hash
//! equally. The outside channels and the bot's inbox answer what the test scripted, and remember
//! what they were sent.

mod store;

pub use store::MemoryStore;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;

use time::{Duration, OffsetDateTime};

use dibs_domain::hot_rule::HotRuleRegistry;
use dibs_domain::ids::{EventId, ProjectId};
use dibs_domain::notify::{ChannelAddress, ChannelKind, ConfirmCode};
use dibs_domain::ref_scheme::RefSchemeRegistry;

use crate::dependencies::Dependencies;
use crate::ports::{
    ChannelRegistry, ChannelSender, Clock, EventNotifier, IdGen, LinkInbox, LinkUpdate, Outgoing,
    SendFailure, TokenGenerator, TokenHasher,
};
use crate::token::{SecretToken, TokenHash};

/// A clock that stands still until moved.
#[derive(Debug)]
pub struct FixedClock {
    now: Mutex<OffsetDateTime>,
}

impl FixedClock {
    /// A clock showing `at`.
    pub fn new(at: OffsetDateTime) -> Self {
        Self {
            now: Mutex::new(at),
        }
    }

    /// Sets the time.
    pub fn set(&self, at: OffsetDateTime) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = at;
    }

    /// Moves the time forward.
    pub fn advance(&self, by: Duration) {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        *now += by;
    }
}

impl Clock for FixedClock {
    fn now(&self) -> OffsetDateTime {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Ids 1, 2, 3, … in the order asked: never 0, and far below `i64::MAX` for any test's length.
#[derive(Debug, Default)]
pub struct SequentialIds {
    last: AtomicU64,
}

impl IdGen for SequentialIds {
    fn next(&self) -> u64 {
        self.last.fetch_add(1, Ordering::SeqCst) + 1
    }
}

/// Distinct, predictable secrets: the n-th one carries n in its first random bits, so each has its
/// own prefix.
#[derive(Debug, Default)]
pub struct CountingTokens {
    issued: AtomicU64,
}

impl TokenGenerator for CountingTokens {
    fn generate(&self) -> SecretToken {
        let n = self.issued.fetch_add(1, Ordering::SeqCst) + 1;
        let mut bits = [0x5a; 32];
        bits[..8].copy_from_slice(&n.to_le_bytes());
        SecretToken::from_random(&bits)
    }
}

/// A hasher whose hash is the secret written backwards behind a marker: equal secrets hash equally,
/// and no hash equals its secret.
#[derive(Debug, Default)]
pub struct ReversingHasher;

impl TokenHasher for ReversingHasher {
    fn hash(&self, token: &SecretToken) -> TokenHash {
        TokenHash::new(format!(
            "hash:{}",
            token.expose().chars().rev().collect::<String>()
        ))
    }

    fn hash_code(&self, code: &ConfirmCode) -> TokenHash {
        TokenHash::new(format!(
            "code:{}",
            code.expose().chars().rev().collect::<String>()
        ))
    }
}

/// A notifier that remembers every call.
#[derive(Debug, Default)]
pub struct RecordingNotifier {
    calls: Mutex<Vec<(ProjectId, EventId)>>,
}

impl RecordingNotifier {
    /// Every call so far, oldest first.
    pub fn calls(&self) -> Vec<(ProjectId, EventId)> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl EventNotifier for RecordingNotifier {
    fn notify(&self, project: ProjectId, last: EventId) {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((project, last));
    }
}

/// One call a [`RecordingSender`] received, and how it answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentCall {
    /// Where it was to go.
    pub to: ChannelAddress,
    /// What was to go there.
    pub what: Outgoing,
    /// Whether the channel took it.
    pub taken: bool,
}

/// A channel of one kind that answers each send with the next answer a test scripted, and takes
/// every send once the script is spent; it remembers every call.
#[derive(Debug)]
pub struct RecordingSender {
    kind: ChannelKind,
    answers: Mutex<VecDeque<Result<(), SendFailure>>>,
    calls: Mutex<Vec<SentCall>>,
}

impl RecordingSender {
    /// A channel of `kind` that takes everything until told otherwise.
    pub fn new(kind: ChannelKind) -> Self {
        Self {
            kind,
            answers: Mutex::new(VecDeque::new()),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Queues answers for the next sends, in order.
    pub fn answer(&self, answers: impl IntoIterator<Item = Result<(), SendFailure>>) {
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(answers);
    }

    /// Every call so far, oldest first.
    pub fn calls(&self) -> Vec<SentCall> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What the channel took, oldest first.
    pub fn taken(&self) -> Vec<SentCall> {
        self.calls().into_iter().filter(|call| call.taken).collect()
    }
}

#[async_trait]
impl ChannelSender for RecordingSender {
    fn kind(&self) -> ChannelKind {
        self.kind
    }

    async fn send(&self, to: &ChannelAddress, what: &Outgoing) -> Result<(), SendFailure> {
        let answer = self
            .answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or(Ok(()));
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(SentCall {
                to: to.clone(),
                what: what.clone(),
                taken: answer.is_ok(),
            });
        answer
    }
}

/// A bot's inbox that hands out the batches of messages a test scripted, one batch per read, and
/// nothing once they are spent; it counts its reads.
#[derive(Debug)]
pub struct ScriptedInbox {
    bot_name: String,
    batches: Mutex<VecDeque<Result<Vec<LinkUpdate>, SendFailure>>>,
    reads: AtomicUsize,
}

impl ScriptedInbox {
    /// An empty inbox of the bot of this name.
    pub fn new(bot_name: &str) -> Self {
        Self {
            bot_name: bot_name.to_owned(),
            batches: Mutex::new(VecDeque::new()),
            reads: AtomicUsize::new(0),
        }
    }

    /// Queues the batch the next read hands out.
    pub fn deliver(&self, batch: Result<Vec<LinkUpdate>, SendFailure>) {
        self.batches
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(batch);
    }

    /// How many times it was read.
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl LinkInbox for ScriptedInbox {
    fn bot_name(&self) -> &str {
        &self.bot_name
    }

    async fn updates(&self) -> Result<Vec<LinkUpdate>, SendFailure> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.batches
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or_else(|| Ok(Vec::new()))
    }
}

/// One fake of every port, kept so a test can move the clock, read the store and see the
/// notifications after driving the use cases built from [`Fakes::dependencies`].
#[derive(Clone)]
pub struct Fakes {
    /// The store.
    pub store: Arc<MemoryStore>,
    /// The clock.
    pub clock: Arc<FixedClock>,
    /// The id generator.
    pub ids: Arc<SequentialIds>,
    /// The secret generator.
    pub tokens: Arc<CountingTokens>,
    /// The hasher.
    pub hasher: Arc<ReversingHasher>,
    /// The notifier.
    pub notifier: Arc<RecordingNotifier>,
}

impl Fakes {
    /// Fresh fakes with the clock at `at`.
    pub fn new(at: OffsetDateTime) -> Self {
        Self {
            store: Arc::new(MemoryStore::default()),
            clock: Arc::new(FixedClock::new(at)),
            ids: Arc::new(SequentialIds::default()),
            tokens: Arc::new(CountingTokens::default()),
            hasher: Arc::new(ReversingHasher),
            notifier: Arc::new(RecordingNotifier::default()),
        }
    }

    /// The fakes as the use cases take them, with the standard hot-rule kinds and reference
    /// schemes.
    pub fn dependencies(&self) -> Dependencies {
        Dependencies {
            store: self.store.clone(),
            clock: self.clock.clone(),
            ids: self.ids.clone(),
            tokens: self.tokens.clone(),
            hasher: self.hasher.clone(),
            notifier: self.notifier.clone(),
            hot_rules: Arc::new(HotRuleRegistry::standard()),
            ref_schemes: Arc::new(RefSchemeRegistry::standard()),
            channels: Arc::new(ChannelRegistry::default()),
            link_inbox: None,
            public_url: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_secrets_are_never_repeated() {
        let ids = SequentialIds::default();
        assert_eq!((ids.next(), ids.next()), (1, 2));
        let tokens = CountingTokens::default();
        let (a, b) = (tokens.generate(), tokens.generate());
        assert_ne!(a.expose(), b.expose());
        assert_ne!(a.prefix(), b.prefix());
        let hasher = ReversingHasher;
        assert_eq!(
            hasher.hash(&a),
            hasher.hash(&SecretToken::parse(a.expose()).unwrap())
        );
        assert_ne!(hasher.hash(&a).as_str(), a.expose());
    }

    #[test]
    fn the_clock_moves_only_when_told() {
        let clock = FixedClock::new(OffsetDateTime::UNIX_EPOCH);
        assert_eq!(clock.now(), OffsetDateTime::UNIX_EPOCH);
        clock.advance(Duration::minutes(5));
        assert_eq!(
            clock.now(),
            OffsetDateTime::UNIX_EPOCH + Duration::minutes(5)
        );
        clock.set(OffsetDateTime::UNIX_EPOCH);
        assert_eq!(clock.now(), OffsetDateTime::UNIX_EPOCH);
    }
}
