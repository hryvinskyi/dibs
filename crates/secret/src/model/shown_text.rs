//! The text of a file that will run, for the person to read before they approve it.

use std::fmt;

/// What the window can show of a script, or of a file an argument names: the beginning of it, how
/// long the whole is, or that it is no text.
///
/// It is made from the same read that gave the file's digest, so the person reads what is approved.
/// It is for the approval window alone: it is no part of a key (the digest is), and it is never put
/// into a rule, the journal or an answer, so its `Debug` shows its length only.
#[derive(Clone, PartialEq, Eq)]
pub struct ShownText {
    text: Option<String>,
    whole: u64,
}

impl ShownText {
    /// The most of a file's text that is kept for the window, in bytes, for all files of one request
    /// together. What is past it is only hashed.
    pub const MAX_BYTES: usize = 64 * 1024;

    /// What can be shown of a file of `whole` bytes, as many as its digest was made of, that starts
    /// with `read`. Where the read stopped
    /// short of the end and inside a character, that character counts as left out. Anything else that
    /// is not UTF-8 makes the file no text.
    pub fn of(read: &[u8], whole: u64) -> Self {
        let cut = (read.len() as u64) < whole;
        let text = match std::str::from_utf8(read) {
            Ok(text) => Some(text),
            // No length of the error means the read ended before the character did.
            Err(error) if cut && error.error_len().is_none() => {
                std::str::from_utf8(&read[..error.valid_up_to()]).ok()
            }
            Err(_) => None,
        };
        Self {
            text: text.map(str::to_owned),
            whole,
        }
    }

    /// The text to show, not yet made safe to show; none when the file is no text.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// How long the whole file is, in bytes.
    pub const fn whole(&self) -> u64 {
        self.whole
    }

    /// How many bytes of the file the text does not show: 0 when it is whole.
    pub fn left_out(&self) -> u64 {
        self.whole.saturating_sub(self.shown())
    }

    /// How many bytes of it are shown.
    fn shown(&self) -> u64 {
        self.text.as_ref().map_or(0, |text| text.len() as u64)
    }
}

impl fmt::Debug for ShownText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ShownText({} of {} bytes)", self.shown(), self.whole)
    }
}

#[cfg(test)]
mod tests;
