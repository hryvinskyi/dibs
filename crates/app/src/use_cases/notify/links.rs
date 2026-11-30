//! Linking a chat to a member by the code they send the server's bot from it.

use std::sync::Arc;

use dibs_domain::notify::{ConfirmCode, link_refused_text, linked_text};

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{ChannelRegistry, Clock, LinkInbox, LinkUpdate, Outgoing, Store, TokenHasher};
use crate::records::{ChannelRecord, ChannelState};
use crate::work::Work;

/// The command a message starts with to link its chat.
const START: &str = "/start";

/// What one pass did.
#[derive(Debug, Default)]
pub struct LinkReport {
    /// How many messages the inbox handed out.
    pub read: usize,
    /// How many chats were linked.
    pub linked: usize,
    /// How many link commands were refused.
    pub refused: usize,
    /// Whether the inbox could not be read this time.
    pub inbox_failed: bool,
}

/// Reads the bot's inbox once, when a link waits somewhere for its code, and answers every
/// message that asks to link its chat. A message of the form `/start <code>` from a person's own
/// chat with the bot, whose code is that of a pending link still valid of a member still in their
/// project, makes that chat the member's confirmed channel, and the bot says so in it. Any other
/// `/start` is refused in the chat it came from: a code unknown or expired, no code at all, or a
/// chat that is not one person's, since everyone in a group would read what dibs sends there; a
/// refused code stays pending. Every other message is left unanswered. The service runs it on a
/// schedule; it acts for nobody and records no event.
pub struct TakeChannelLinks {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hasher: Arc<dyn TokenHasher>,
    channels: Arc<ChannelRegistry>,
    link_inbox: Option<Arc<dyn LinkInbox>>,
}

/// What the bot answers a link command.
enum Answer {
    /// The chat was linked; the text says so.
    Linked(String),
    /// The command links nothing.
    Refused,
}

impl TakeChannelLinks {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hasher: deps.hasher.clone(),
            channels: deps.channels.clone(),
            link_inbox: deps.link_inbox.clone(),
        }
    }

    /// Runs one pass.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails; a failed read of the inbox is in the report.
    pub async fn execute(&self) -> Result<LinkReport, AppError> {
        let mut report = LinkReport::default();
        let Some(inbox) = &self.link_inbox else {
            return Ok(report);
        };
        let mut tx = self.store.read().await?;
        let waiting = tx
            .unexpired_link_pending_any_project(self.clock.now())
            .await?;
        drop(tx);
        if !waiting {
            return Ok(report);
        }
        let updates = match inbox.updates().await {
            Ok(updates) => updates,
            Err(failure) => {
                tracing::warn!(reason = %failure.reason, "the bot's messages could not be read");
                report.inbox_failed = true;
                return Ok(report);
            }
        };
        for update in updates {
            report.read += 1;
            let Some(code) = start_code(&update.text) else {
                continue;
            };
            let answer = match code {
                Some(code) if update.private => self.link(&update, &code).await?,
                _ => Answer::Refused,
            };
            let text = match answer {
                Answer::Linked(text) => {
                    report.linked += 1;
                    text
                }
                Answer::Refused => {
                    report.refused += 1;
                    link_refused_text()
                }
            };
            self.reply(&update, text).await;
        }
        Ok(report)
    }

    /// Links the update's chat to the member whose pending link this code is, when it still may
    /// be.
    async fn link(&self, update: &LinkUpdate, code: &ConfirmCode) -> Result<Answer, AppError> {
        let now = self.clock.now();
        let hash = self.hasher.hash_code(code);
        let mut tx = self.store.begin().await?;
        let Some(found) = tx.pending_link_by_code_any_project(&hash).await? else {
            return Ok(Answer::Refused);
        };
        let mut work = Work::adopt(tx, found.project);
        let channel = found.record;
        let valid =
            matches!(channel.state, ChannelState::Pending { expires_at, .. } if now < expires_at);
        let member = work.member(found.project, channel.member).await?;
        let project = work.project(found.project).await?;
        let (true, true, Some(member), Some(project)) = (
            valid,
            channel.kind == update.chat.kind(),
            member.filter(|member| member.is_present()),
            project,
        ) else {
            return Ok(Answer::Refused);
        };
        let linked = ChannelRecord {
            state: ChannelState::Confirmed {
                address: update.chat.clone(),
                at: now,
            },
            ..channel
        };
        work.put_channel(found.project, &linked).await?;
        work.commit_quietly().await?;
        Ok(Answer::Linked(linked_text(&project.slug, &member.handle)))
    }

    /// Sends the bot's answer to the chat; a reply that does not go out is logged and dropped.
    async fn reply(&self, update: &LinkUpdate, text: String) {
        let kind = update.chat.kind();
        let Some(sender) = self.channels.get(kind) else {
            return;
        };
        if let Err(failure) = sender.send(&update.chat, &Outgoing::Plain(text)).await {
            tracing::warn!(
                channel = %kind,
                reason = %failure.reason,
                "the bot's reply was not sent"
            );
        }
    }
}

/// The code of a link command: `None` for a message that is no link command, `Some(None)` for
/// one with no code, or one whose code is no code dibs makes.
fn start_code(text: &str) -> Option<Option<ConfirmCode>> {
    let text = text.trim();
    let (command, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    (command == START).then(|| ConfirmCode::parse(rest.trim()).ok())
}
