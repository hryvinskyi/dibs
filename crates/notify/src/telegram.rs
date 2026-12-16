//! The Telegram channel: the server's bot sends to a member's linked chat and reads the messages
//! that link a chat.
//!
//! The bot's token is part of every request's URL, so no error of the HTTP client is kept or
//! printed here: each is turned into a failure category at once.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::ports::{ChannelSender, FailureReason, LinkInbox, LinkUpdate, Outgoing, SendFailure};
use yw_app::public_url::PublicUrl;
use yw_domain::notify::{ChannelAddress, ChannelKind, NoticeText};

use crate::http::{api_base, client, no_answer};
use crate::{NotifyError, Secret, address_gone, permanent, transient};

/// Telegram's Bot API.
pub const TELEGRAM_API: &str = "https://api.telegram.org";

/// The most characters a Telegram text of yw holds, below the 4096 Telegram refuses for good
/// above.
const TELEGRAM_MAX_CHARS: usize = 4000;

/// The server's Telegram bot, shared by the sender and the inbox.
#[derive(Clone)]
pub struct TelegramBot {
    inner: Arc<Bot>,
}

/// What a bot's calls need.
struct Bot {
    api: String,
    token: Secret,
    name: String,
    http: reqwest::Client,
}

impl TelegramBot {
    /// The bot of `token`, reached at the Bot API at `api` ([`TELEGRAM_API`] for Telegram
    /// itself), whose username is `name`.
    ///
    /// # Errors
    /// [`NotifyError::Api`] when `api` is no `http://` or `https://` URL, and
    /// [`NotifyError::HttpClient`] when the client cannot be set up.
    pub fn new(api: &str, token: Secret, name: String) -> Result<Self, NotifyError> {
        Ok(Self {
            inner: Arc::new(Bot {
                api: api_base(api)?,
                token,
                name,
                http: client()?,
            }),
        })
    }

    /// The sender of the bot's messages.
    pub fn sender(&self) -> TelegramSender {
        TelegramSender {
            bot: Arc::clone(&self.inner),
        }
    }

    /// The inbox of the bot's messages, which reads from the first one Telegram still holds.
    pub fn inbox(&self) -> TelegramInbox {
        TelegramInbox {
            bot: Arc::clone(&self.inner),
            offset: Mutex::new(0),
        }
    }
}

impl fmt::Debug for TelegramBot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TelegramBot")
    }
}

impl Bot {
    /// Calls `method` with `body`, and answers the status and the body of Telegram's answer.
    async fn call(&self, method: &str, body: &impl Serialize) -> Result<Answer, SendFailure> {
        let url = format!("{}/bot{}/{method}", self.api, self.token.expose());
        let answer = self
            .http
            .post(url)
            .json(body)
            .send()
            .await
            .map_err(|error| no_answer(&error))?;
        let status = answer.status().as_u16();
        let body = answer.bytes().await.map_err(|error| no_answer(&error))?;
        refusal_of(status, &body)?;
        Ok(Answer {
            body: body.to_vec(),
        })
    }
}

/// The body of an answer Telegram gave with success.
struct Answer {
    body: Vec<u8>,
}

/// The refusal Telegram's answer of `status` with `body` carries; `Ok` for a success.
fn refusal_of(status: u16, body: &[u8]) -> Result<(), SendFailure> {
    match status {
        200..=299 => Ok(()),
        429 => Err(transient(FailureReason::Http429)),
        500..=599 => Err(transient(FailureReason::Http5xx)),
        401 => Err(permanent(FailureReason::Credentials)),
        403 => Err(address_gone()),
        400 if says_chat_not_found(body) => Err(address_gone()),
        400..=499 => Err(permanent(FailureReason::Http4xx)),
        _ => Err(permanent(FailureReason::Refused)),
    }
}

/// Whether Telegram's refusal says the chat does not exist.
fn says_chat_not_found(body: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Refusal {
        #[serde(default)]
        description: String,
    }
    serde_json::from_slice::<Refusal>(body).is_ok_and(|refusal| {
        refusal
            .description
            .to_lowercase()
            .contains("chat not found")
    })
}

/// Sends the bot's messages to a chat, as plain text.
pub struct TelegramSender {
    bot: Arc<Bot>,
}

impl fmt::Debug for TelegramSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TelegramSender")
    }
}

/// The body of a `sendMessage` call. Without a parse mode Telegram shows the text as it is, so
/// nothing a member wrote needs escaping.
#[derive(Serialize)]
struct SendMessage<'a> {
    chat_id: i64,
    text: &'a str,
    link_preview_options: LinkPreview,
}

#[derive(Serialize)]
struct LinkPreview {
    is_disabled: bool,
}

#[async_trait]
impl ChannelSender for TelegramSender {
    fn kind(&self) -> ChannelKind {
        ChannelKind::Telegram
    }

    async fn send(&self, to: &ChannelAddress, what: &Outgoing) -> Result<(), SendFailure> {
        let chat_id = to
            .as_str()
            .parse::<i64>()
            .map_err(|_| permanent(FailureReason::Refused))?;
        let text = match what {
            Outgoing::Notice { text, base } => notice_text(text, base),
            Outgoing::Plain(text) => text.clone(),
        };
        self.bot
            .call(
                "sendMessage",
                &SendMessage {
                    chat_id,
                    text: &text,
                    link_preview_options: LinkPreview { is_disabled: true },
                },
            )
            .await
            .map(|_| ())
    }
}

/// The Telegram text of a notice, fitted to [`TELEGRAM_MAX_CHARS`]: the title, then per thing
/// that waits its headline and subject on one line and its link on the next, then the count of
/// the rest.
fn notice_text(text: &NoticeText, base: &PublicUrl) -> String {
    let fitted = text
        .clone()
        .fit(TELEGRAM_MAX_CHARS, base.as_str().chars().count());
    let mut out = fitted.title.clone();
    for line in &fitted.lines {
        out.push_str(&format!(
            "\n• {} — {}\n{}",
            line.headline,
            line.subject,
            base.join(&line.path)
        ));
    }
    if let Some(more) = fitted.more_line() {
        out.push('\n');
        out.push_str(&more);
    }
    out
}

/// The most `getUpdates` calls one read of the inbox makes.
const MOST_READS: usize = 5;

/// Reads the messages the bot received, keeping the read position between reads and confirming
/// to Telegram what it read. A message handed out before Telegram had it confirmed comes again
/// after a restart, with the time it was sent.
pub struct TelegramInbox {
    bot: Arc<Bot>,
    /// The first update not read yet, kept for the life of the process.
    offset: Mutex<i64>,
}

impl fmt::Debug for TelegramInbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TelegramInbox")
    }
}

/// The body of a `getUpdates` call: what follows the read position, at once, messages only.
#[derive(Serialize)]
struct GetUpdates {
    offset: i64,
    timeout: u32,
    allowed_updates: [&'static str; 1],
}

/// Telegram's answer to `getUpdates`.
#[derive(Deserialize)]
struct Updates {
    result: Vec<Update>,
}

#[derive(Deserialize)]
struct Update {
    update_id: i64,
    #[serde(default)]
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    chat: Chat,
    #[serde(default)]
    text: Option<String>,
    /// When the chat sent it, in Unix seconds.
    #[serde(default)]
    date: Option<i64>,
}

#[derive(Deserialize)]
struct Chat {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
}

impl TelegramInbox {
    fn offset(&self) -> i64 {
        *self.offset.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read_past(&self, update_id: i64) {
        let mut offset = self.offset.lock().unwrap_or_else(PoisonError::into_inner);
        *offset = (*offset).max(update_id.saturating_add(1));
    }

    /// One `getUpdates` from the read position, which moves past every update it answers.
    async fn read_once(&self) -> Result<Batch, SendFailure> {
        let answer = self
            .bot
            .call(
                "getUpdates",
                &GetUpdates {
                    offset: self.offset(),
                    timeout: 0,
                    allowed_updates: ["message"],
                },
            )
            .await?;
        let updates = serde_json::from_slice::<Updates>(&answer.body)
            .map_err(|_| permanent(FailureReason::Refused))?;
        let held_any = !updates.result.is_empty();
        let mut messages = Vec::new();
        for update in updates.result {
            self.read_past(update.update_id);
            let Some(message) = update.message else {
                continue;
            };
            let Some(text) = message.text else {
                continue;
            };
            let Some(sent_at) = message
                .date
                .and_then(|date| OffsetDateTime::from_unix_timestamp(date).ok())
            else {
                continue;
            };
            let Ok(chat) =
                ChannelAddress::parse(ChannelKind::Telegram, &message.chat.id.to_string())
            else {
                continue;
            };
            messages.push(LinkUpdate {
                chat,
                private: message.chat.kind == "private",
                text,
                sent_at,
            });
        }
        Ok(Batch { messages, held_any })
    }
}

/// What one `getUpdates` answered.
struct Batch {
    /// The messages with a text and a time, each with its chat.
    messages: Vec<LinkUpdate>,
    /// Whether Telegram answered any update at all, a message without a text too.
    held_any: bool,
}

#[async_trait]
impl LinkInbox for TelegramInbox {
    fn bot_name(&self) -> &str {
        &self.bot.name
    }

    /// Reads again past each batch until Telegram answers an empty one, at most
    /// [`MOST_READS`] times: Telegram drops an update only once a later read starts past it, so the
    /// empty read confirms every update handed out. A failed later read, or the last of the reads,
    /// hands out what was read unconfirmed: the next call's first read confirms it, and after a
    /// restart Telegram hands it out again.
    async fn updates(&self) -> Result<Vec<LinkUpdate>, SendFailure> {
        let mut read = Vec::new();
        for attempt in 0..MOST_READS {
            match self.read_once().await {
                Ok(batch) => {
                    read.extend(batch.messages);
                    if !batch.held_any {
                        break;
                    }
                }
                Err(failure) if attempt == 0 => return Err(failure),
                Err(_) => break,
            }
        }
        Ok(read)
    }
}
