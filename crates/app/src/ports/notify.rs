//! The outside channels dibs tells members through, and the inbox the server's bot reads the
//! messages that link a chat from.
//!
//! A [`ChannelSender`] sends one text to one address and answers how it failed, as a category it
//! chose itself: it never retries, since the next pass of the sender is the retry, and nothing it
//! answers carries a token, an address, a code or the channel's own words. The use cases pick a
//! sender from the [`ChannelRegistry`] by the kind of the member's channel.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;

use dibs_domain::notify::{ChannelAddress, ChannelKind, NoticeText, SendFailureKind};

#[cfg(test)]
mod tests;

/// The address members open dibs at: `https://` and a host, or `http://` for a loopback host
/// (`localhost`, `127.0.0.1`, `[::1]`), with a port if any, no path but `/`, no query and no
/// fragment. It is kept without a trailing slash, so a path appended to it starts with its own.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicUrl(String);

/// Why a text is not a public address, one rule per variant. None quotes the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PublicUrlError {
    /// It starts with neither `https://` nor `http://`.
    #[error("the public address starts with https://, or with http:// for a loopback host")]
    Scheme,
    /// It is `http://` for a host other than a loopback one.
    #[error("the public address uses http:// only for localhost, 127.0.0.1 or [::1]; use https://")]
    NotLoopback,
    /// It names no host, or a host with a space or a control character.
    #[error("the public address names a host, like https://dibs.example.com")]
    Host,
    /// It has a path other than `/`, a query or a fragment.
    #[error("the public address is the scheme and host only, with no path, query or fragment")]
    Path,
}

/// The hosts `http://` is accepted for: the machine itself, which nobody can listen in on.
const LOOPBACK_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

impl PublicUrl {
    /// The public address `text` names.
    ///
    /// # Errors
    /// The [`PublicUrlError`] of the first rule the text breaks.
    pub fn parse(text: &str) -> Result<Self, PublicUrlError> {
        let (secure, rest) = match text.strip_prefix("https://") {
            Some(rest) => (true, rest),
            None => (
                false,
                text.strip_prefix("http://").ok_or(PublicUrlError::Scheme)?,
            ),
        };
        if rest.contains(['?', '#']) {
            return Err(PublicUrlError::Path);
        }
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        if !path.is_empty() {
            return Err(PublicUrlError::Path);
        }
        if authority.is_empty()
            || authority
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '@')
        {
            return Err(PublicUrlError::Host);
        }
        let host = host_of(authority);
        if host.is_empty() {
            return Err(PublicUrlError::Host);
        }
        if !secure && !LOOPBACK_HOSTS.contains(&host) {
            return Err(PublicUrlError::NotLoopback);
        }
        Ok(Self(text.trim_end_matches('/').to_owned()))
    }

    /// The address as it is kept: no trailing slash.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The full address of a path below it, such as the inbox path of a notice's line.
    pub fn join(&self, path: &str) -> String {
        format!("{}{path}", self.0)
    }
}

/// The host of an authority, without its port: a bracketed IPv6 address up to its `]`, any other
/// up to its `:`.
fn host_of(authority: &str) -> &str {
    if authority.starts_with('[') {
        return authority
            .find(']')
            .and_then(|end| authority.get(..=end))
            .unwrap_or_default();
    }
    authority
        .split_once(':')
        .map_or(authority, |(host, _)| host)
}

impl fmt::Debug for PublicUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PublicUrl").field(&self.0).finish()
    }
}

impl fmt::Display for PublicUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a channel is asked to send. The channel prints it in its own form and escapes what
/// members wrote as it requires.
#[derive(Clone, PartialEq, Eq)]
pub enum Outgoing {
    /// A notice of what waits for a member: each line's path is opened below `base`.
    Notice {
        /// The notice, before the channel fits it to its length limit and prints it.
        text: NoticeText,
        /// The server's public address, put in front of each line's path.
        base: PublicUrl,
    },
    /// A text dibs wrote, sent as it is: a confirmation code, or the reply to a link.
    Plain(String),
}

impl fmt::Debug for Outgoing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Notice { text, base } => f
                .debug_struct("Notice")
                .field("text", text)
                .field("base", base)
                .finish(),
            Self::Plain(_) => f.write_str("Plain(***)"),
        }
    }
}

/// Why a channel did not take a text, as a short category the adapter chose. It carries no text
/// of the channel's, so it may be logged and stored as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendFailure {
    /// Whether the send may be tried again, is given up, or also breaks the member's channel.
    pub kind: SendFailureKind,
    /// The category of the failure.
    pub reason: FailureReason,
}

/// The categories a failed send is told by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FailureReason {
    /// No answer came in time.
    Timeout,
    /// The connection was refused, or the channel refused the request for a reason of its own.
    Refused,
    /// The channel answered that too much was sent.
    Http429,
    /// The channel answered an error of its own.
    Http5xx,
    /// The channel answered that the request was wrong.
    Http4xx,
    /// The mail server answered that it may take the mail later.
    Smtp4xx,
    /// The mail server refused the mail.
    Smtp5xx,
    /// The channel answered that the address does not exist or refuses the server's bot.
    UnknownAddress,
    /// The channel refused the server's own credentials: a matter for the operator, not for the
    /// member whose channel it is.
    Credentials,
}

impl FailureReason {
    /// The category as a short, stable text: `timeout`, `refused`, `http 429`, `http 5xx`,
    /// `http 4xx`, `smtp 4xx`, `smtp 5xx`, `unknown address` or `credentials`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Refused => "refused",
            Self::Http429 => "http 429",
            Self::Http5xx => "http 5xx",
            Self::Http4xx => "http 4xx",
            Self::Smtp4xx => "smtp 4xx",
            Self::Smtp5xx => "smtp 5xx",
            Self::UnknownAddress => "unknown address",
            Self::Credentials => "credentials",
        }
    }

    /// Whether the operator of the server must act on it, because the server's own credentials
    /// were refused.
    pub const fn concerns_operator(self) -> bool {
        matches!(self, Self::Credentials)
    }
}

impl fmt::Display for FailureReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One kind of outside channel: sends a text to an address of its kind, once.
#[async_trait]
pub trait ChannelSender: Send + Sync {
    /// The kind of channel it sends on.
    fn kind(&self) -> ChannelKind;

    /// Sends `what` to `to`, once, within the adapter's own time limit, which stays below the
    /// limit a request to the server has.
    ///
    /// # Errors
    /// The [`SendFailure`] of a text the channel did not take.
    async fn send(&self, to: &ChannelAddress, what: &Outgoing) -> Result<(), SendFailure>;
}

/// A message the server's bot received in a chat, which may link that chat to a member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkUpdate {
    /// The chat it came from, as an address dibs can send to.
    pub chat: ChannelAddress,
    /// Whether the chat is one person's own chat with the bot. Only such a chat may become a
    /// member's channel, since everyone in a group would read what dibs sends there.
    pub private: bool,
    /// What was written.
    pub text: String,
    /// When the chat sent it, by the channel's clock.
    pub sent_at: OffsetDateTime,
}

/// The messages the server's bot received since the last read. The adapter keeps its own read
/// position for as long as it runs; a message it handed out before a restart may be handed out
/// again. One sent longer ago than a code lives is known by when it was sent and gets no answer;
/// one handed out again sooner is answered as if it were new.
#[async_trait]
pub trait LinkInbox: Send + Sync {
    /// The bot's name, which a member writes to.
    fn bot_name(&self) -> &str;

    /// The messages received since the last call, oldest first.
    ///
    /// # Errors
    /// The [`SendFailure`] of a read the channel did not answer.
    async fn updates(&self) -> Result<Vec<LinkUpdate>, SendFailure>;
}

/// The channels the server can send on, one sender per kind.
#[derive(Clone, Default)]
pub struct ChannelRegistry {
    senders: BTreeMap<ChannelKind, Arc<dyn ChannelSender>>,
}

impl ChannelRegistry {
    /// The registry of these senders, each under its kind; of two senders of one kind, the later
    /// one is kept.
    pub fn new(senders: impl IntoIterator<Item = Arc<dyn ChannelSender>>) -> Self {
        Self {
            senders: senders
                .into_iter()
                .map(|sender| (sender.kind(), sender))
                .collect(),
        }
    }

    /// The sender of this kind; `None` when the server sends on no channel of it.
    pub fn get(&self, kind: ChannelKind) -> Option<&Arc<dyn ChannelSender>> {
        self.senders.get(&kind)
    }

    /// The kinds it sends on, ordered by kind.
    pub fn kinds(&self) -> impl Iterator<Item = ChannelKind> + '_ {
        self.senders.keys().copied()
    }

    /// Whether it sends on no channel at all.
    pub fn is_empty(&self) -> bool {
        self.senders.is_empty()
    }
}

impl fmt::Debug for ChannelRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.senders.keys()).finish()
    }
}
