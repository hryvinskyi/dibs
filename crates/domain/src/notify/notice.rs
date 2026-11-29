//! What a channel says: the notice that lists what waits for a member, fitted to a channel's
//! length limit, and the texts of a channel's confirmation.

use crate::handle::Handle;
use crate::ids::{MessageId, ThreadId};
use crate::message::{Importance, Subject};
use crate::project::ProjectSlug;

use super::code::{CONFIRM_FOR, ConfirmCode};

/// The most lines one notice lists; the rest are counted.
pub const LINES_PER_NOTICE: usize = 20;

/// The characters a channel may add around the parts of one line when it prints it: a bullet, a
/// dash, link markup and line breaks. A channel that prints more around a line than this would
/// overrun the limit it fitted the notice to.
pub const LINE_OVERHEAD: usize = 16;

/// The most characters of a conversation's subject a notice that had to be shortened keeps.
const SUBJECT_MAX: usize = 80;

/// What a line of a notice tells about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoticeKind {
    /// An urgent message.
    UrgentMessage,
    /// A high message.
    HighMessage,
    /// An escalation that waits for the member as arbiter.
    Escalation,
}

impl NoticeKind {
    /// The kind of a line about a message of this importance; `None` for an ordinary message,
    /// which is never told about.
    pub const fn for_message(importance: Importance) -> Option<Self> {
        match importance {
            Importance::Urgent => Some(Self::UrgentMessage),
            Importance::High => Some(Self::HighMessage),
            Importance::Normal => None,
        }
    }

    /// The line's headline, naming the member it is from, or dibs when no member is.
    fn headline(self, from: Option<&Handle>) -> String {
        match (self, from) {
            (Self::Escalation, _) => "An escalation waits for you as arbiter".to_owned(),
            (Self::UrgentMessage, Some(from)) => format!("An urgent message from {from}"),
            (Self::HighMessage, Some(from)) => format!("A high message from {from}"),
            (Self::UrgentMessage | Self::HighMessage, None) => "A message from dibs".to_owned(),
        }
    }
}

/// One thing a notice tells about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeLine {
    /// What it is.
    pub kind: NoticeKind,
    /// The member the message speaks for; `None` when it speaks for nobody.
    pub from: Option<Handle>,
    /// The subject of its conversation.
    pub subject: Subject,
    /// Where it opens, below the server's public address ([`inbox_path`]).
    pub path: String,
}

/// Where a message opens in the inbox, below the server's public address.
pub fn inbox_path(thread: ThreadId, message: MessageId) -> String {
    format!("/ui/inbox/{thread}#m-{message}")
}

/// The text of a notice, before a channel prints and escapes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeText {
    /// Its title: the project and how much waits, or the one line's headline.
    pub title: String,
    /// Its lines, at most [`LINES_PER_NOTICE`].
    pub lines: Vec<NoticeTextLine>,
    /// How many more things wait than it lists.
    pub more: usize,
}

/// One line of a notice's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeTextLine {
    /// What waits, and from whom.
    pub headline: String,
    /// The subject of its conversation, as the member wrote it: a channel escapes it.
    pub subject: String,
    /// Where it opens, below the server's public address.
    pub path: String,
}

impl NoticeText {
    /// The line that counts what the notice does not list; `None` when it lists everything.
    pub fn more_line(&self) -> Option<String> {
        (self.more > 0).then(|| format!("and {} more", self.more))
    }

    /// The most characters a channel prints for it, with a public address of `base_url_len`
    /// characters in front of each path: the title and a line break, each line's parts with
    /// [`LINE_OVERHEAD`], and the line that counts the rest with a line break.
    pub fn length(&self, base_url_len: usize) -> usize {
        let lines: usize = self
            .lines
            .iter()
            .map(|line| {
                chars(&line.headline)
                    + chars(&line.subject)
                    + chars(&line.path)
                    + base_url_len
                    + LINE_OVERHEAD
            })
            .sum();
        let more = self.more_line().map_or(0, |line| chars(&line) + 1);
        chars(&self.title) + 1 + lines + more
    }

    /// The notice fitted to `max_chars` (see [`NoticeText::length`]), for a channel that refuses
    /// a longer text. A notice within the limit is left as it is. Otherwise each subject is cut to
    /// at most 80 characters ending in "…", and lines are moved from the end into the count of the
    /// rest until it fits; the first line always stays.
    #[must_use]
    pub fn fit(mut self, max_chars: usize, base_url_len: usize) -> Self {
        if self.length(base_url_len) <= max_chars {
            return self;
        }
        for line in &mut self.lines {
            line.subject = shortened(&line.subject);
        }
        while self.lines.len() > 1 && self.length(base_url_len) > max_chars {
            self.lines.pop();
            self.more += 1;
        }
        self
    }
}

/// The number of characters of `text`.
fn chars(text: &str) -> usize {
    text.chars().count()
}

/// `text` cut to at most [`SUBJECT_MAX`] characters, the last of them "…" when it was cut.
fn shortened(text: &str) -> String {
    if chars(text) <= SUBJECT_MAX {
        return text.to_owned();
    }
    let mut kept: String = text.chars().take(SUBJECT_MAX - 1).collect();
    kept.truncate(kept.trim_end().len());
    kept.push('…');
    kept
}

/// The notice that tells a member of `project` what waits for them: the title names the project
/// and how many things wait, or for a single one its headline; it lists the first
/// [`LINES_PER_NOTICE`] in order and counts the rest.
pub fn notice(project: &ProjectSlug, lines: Vec<NoticeLine>) -> NoticeText {
    let total = lines.len();
    let mut text_lines: Vec<NoticeTextLine> = lines
        .into_iter()
        .map(|line| NoticeTextLine {
            headline: line.kind.headline(line.from.as_ref()),
            subject: line.subject.to_string(),
            path: line.path,
        })
        .collect();
    let summary = match text_lines.as_slice() {
        [only] => only.headline.clone(),
        _ => format!("{total} things waiting for you"),
    };
    text_lines.truncate(LINES_PER_NOTICE);
    NoticeText {
        title: format!("dibs · {project}: {summary}"),
        more: total.saturating_sub(text_lines.len()),
        lines: text_lines,
    }
}

/// The text that carries a confirmation code to the channel it confirms.
pub fn confirm_text(project: &ProjectSlug, code: &ConfirmCode) -> String {
    format!(
        "Your dibs confirmation code for {project} is {}. It expires in {} minutes.",
        code.expose(),
        CONFIRM_FOR.whole_minutes()
    )
}

/// The reply that tells a chat it is now the member's channel.
pub fn linked_text(project: &ProjectSlug, member: &Handle) -> String {
    format!("Linked: dibs will tell you here when something waits for {member} in {project}.")
}

/// The reply to a code that links no chat.
pub fn link_refused_text() -> String {
    "That code is not valid or has expired. Ask dibs for a new one with `dibs notify telegram`."
        .to_owned()
}
