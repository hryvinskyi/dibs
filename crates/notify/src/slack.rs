//! The Slack channel: a direct message from the server's bot to a member.

use std::fmt;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use yw_app::ports::{ChannelSender, FailureReason, Outgoing, SendFailure};
use yw_app::public_url::PublicUrl;
use yw_domain::notify::{ChannelAddress, ChannelKind, NoticeText, NoticeTextLine};

use crate::http::{api_base, client, no_answer};
use crate::{NotifyError, Secret, address_gone, permanent, transient};

/// Slack's Web API.
pub const SLACK_API: &str = "https://slack.com/api";

/// The most characters a Slack text of yw holds: what Slack shows of one message unfolded.
const SLACK_MAX_CHARS: usize = 3500;

/// The answers of Slack that say the member's address is gone or no longer takes the bot.
const ADDRESS_GONE: [&str; 3] = ["user_not_found", "channel_not_found", "account_inactive"];

/// The answers of Slack that refuse the server's own token.
const CREDENTIALS: [&str; 3] = ["invalid_auth", "not_authed", "token_revoked"];

/// Posts a direct message to a Slack member through `chat.postMessage`, with the bot's token.
pub struct SlackSender {
    endpoint: String,
    token: Secret,
    http: reqwest::Client,
}

impl SlackSender {
    /// A sender that posts through the Web API at `api` ([`SLACK_API`] for Slack itself) with
    /// the bot token `token`.
    ///
    /// # Errors
    /// [`NotifyError::Api`] when `api` is no `http://` or `https://` URL, and
    /// [`NotifyError::HttpClient`] when the client cannot be set up.
    pub fn new(api: &str, token: Secret) -> Result<Self, NotifyError> {
        Ok(Self {
            endpoint: format!("{}/chat.postMessage", api_base(api)?),
            token,
            http: client()?,
        })
    }
}

impl fmt::Debug for SlackSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SlackSender")
    }
}

/// The body of a `chat.postMessage` call.
#[derive(Serialize)]
struct PostMessage<'a> {
    channel: &'a str,
    text: &'a str,
    unfurl_links: bool,
    unfurl_media: bool,
}

/// What Slack answers a call with.
#[derive(Deserialize)]
struct Answer {
    ok: bool,
    #[serde(default)]
    error: String,
}

#[async_trait]
impl ChannelSender for SlackSender {
    fn kind(&self) -> ChannelKind {
        ChannelKind::Slack
    }

    async fn send(&self, to: &ChannelAddress, what: &Outgoing) -> Result<(), SendFailure> {
        let text = match what {
            Outgoing::Notice { text, base } => notice_text(text, base),
            Outgoing::Plain(text) => escape(text),
        };
        let answer = self
            .http
            .post(&self.endpoint)
            .bearer_auth(self.token.expose())
            .json(&PostMessage {
                channel: to.as_str(),
                text: &text,
                unfurl_links: false,
                unfurl_media: false,
            })
            .send()
            .await
            .map_err(|error| no_answer(&error))?;
        let status = answer.status().as_u16();
        let body = answer.bytes().await.map_err(|error| no_answer(&error))?;
        answer_of(status, &body)
    }
}

/// What Slack's answer of `status` with `body` means for the send.
fn answer_of(status: u16, body: &[u8]) -> Result<(), SendFailure> {
    match status {
        200..=299 => refusal_in(body),
        429 => Err(transient(FailureReason::Http429)),
        500..=599 => Err(transient(FailureReason::Http5xx)),
        400..=499 => Err(permanent(FailureReason::Http4xx)),
        _ => Err(permanent(FailureReason::Refused)),
    }
}

/// The refusal a successful HTTP answer of Slack carries in its body, if any. A body that is not
/// Slack's answer is refused for good, as the endpoint would answer it again.
fn refusal_in(body: &[u8]) -> Result<(), SendFailure> {
    let Ok(answer) = serde_json::from_slice::<Answer>(body) else {
        return Err(permanent(FailureReason::Refused));
    };
    if answer.ok {
        return Ok(());
    }
    let word = answer.error.as_str();
    Err(if ADDRESS_GONE.contains(&word) {
        address_gone()
    } else if CREDENTIALS.contains(&word) {
        permanent(FailureReason::Credentials)
    } else if word == "ratelimited" {
        transient(FailureReason::Http429)
    } else {
        permanent(FailureReason::Refused)
    })
}

/// The Slack text of a notice: the title, one line per thing that waits with its link, and the
/// count of the rest. Everything is escaped first and fitted to [`SLACK_MAX_CHARS`] after, so the
/// escapes count towards the limit.
fn notice_text(text: &NoticeText, base: &PublicUrl) -> String {
    let escaped = NoticeText {
        title: escape(&text.title),
        lines: text
            .lines
            .iter()
            .map(|line| NoticeTextLine {
                headline: escape(&line.headline),
                subject: escape(&line.subject),
                path: line.path.clone(),
            })
            .collect(),
        more: text.more,
    };
    let fitted = escaped.fit(SLACK_MAX_CHARS, base.as_str().chars().count());
    let mut out = fitted.title.clone();
    for line in &fitted.lines {
        out.push_str(&format!(
            "\n• {} — {} <{}|open>",
            line.headline,
            without_cut_escape(&line.subject),
            base.join(&line.path)
        ));
    }
    if let Some(more) = fitted.more_line() {
        out.push('\n');
        out.push_str(&more);
    }
    out
}

/// `text` with the three characters Slack reads as markup escaped, so that it can neither mention
/// anyone nor form a link.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A shortened subject without an escape its shortening cut in half: the part from the last `&`
/// that has no `;` after it is dropped before the closing "…".
fn without_cut_escape(subject: &str) -> String {
    let Some(kept) = subject.strip_suffix('…') else {
        return subject.to_owned();
    };
    match kept.rfind('&') {
        Some(at) if !kept.get(at..).unwrap_or_default().contains(';') => {
            format!("{}…", kept.get(..at).unwrap_or_default().trim_end())
        }
        _ => subject.to_owned(),
    }
}
