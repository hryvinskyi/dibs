//! How entries become lines that nobody without the key can change, remove or move unseen.
//!
//! A journal is a file any program of the same user can write. Each line is one JSON document and ends
//! with a line feed:
//!
//! ```text
//! {"mark":"<64 hexadecimal digits>","entry":{…}}
//! ```
//!
//! The mark is the HMAC-SHA-256 under the journal's key of: the field `yw-secret journal v1`; a byte 0;
//! the option of the mark of the line before, none for the first line; and the field of the entry's
//! bytes exactly as they stand. A field is the number of its bytes, 8 bytes with the highest first, and
//! the bytes; an option is a byte 0 for none, or 1 and then the field.
//!
//! A crash can leave the beginning of a line. It stays, and the line after it starts on a line of its
//! own. A line that is not of the form above has no mark written in it, so it counts with one made
//! alike, with a byte 1 in the place of the 0 and all bytes of the line in the place of the entry's. The
//! next line is chained to that. So once a line follows, the key proves that the torn one stood there,
//! with those bytes, when it was written; a line damaged later is not taken for a torn one.
//!
//! Of the last line nothing proves how it ended, and nothing proves that it was the last: lines taken
//! off the end are not noticed.

use hmac::{Hmac, KeyInit, Mac};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use thiserror::Error;
use zeroize::Zeroizing;

use super::JournalEntry;
use crate::model::digest::{read_hex, write_hex};
use crate::model::encoding::Sink;
use crate::model::value::JournalKey;

/// What every mark is made with first. Another form of the lines takes another version.
const VERSION: &[u8] = b"yw-secret journal v1";

/// What a line is made of around its mark and its entry.
const BEFORE_MARK: &[u8] = b"{\"mark\":\"";
const BEFORE_ENTRY: &[u8] = b"\",\"entry\":";
const AFTER_ENTRY: &[u8] = b"}";

/// The length of a mark in a line.
const MARK_DIGITS: usize = 64;

/// Whether the journal is as it was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainState {
    /// Every line holds. Last lines that were cut off are not noticed.
    Holds,
    /// A line was not written to its end, as after a crash. The lines before and after it hold. When it
    /// is the last one, a program that damaged it cannot be told from a crash.
    Torn {
        /// The number of the first such line, from 1.
        line: u64,
    },
    /// A line was changed, removed, moved or put in.
    Broken {
        /// The number of the first line that does not hold, from 1.
        line: u64,
    },
}

/// What a journal says, as far as its key proves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalReading {
    /// The entries, oldest first, up to the first line that does not hold. What comes after that one is
    /// left out even where it was written with the key, since an old line can be put in twice.
    pub entries: Vec<JournalEntry>,
    /// Whether the whole journal holds.
    pub chain: ChainState,
}

/// What the next line is made from: a journal from its last whole line on, or all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEnd(Vec<u8>);

impl JournalEnd {
    /// The end of `journal`, which is all of it that was written so far.
    pub fn whole(journal: Vec<u8>) -> Self {
        Self(journal)
    }

    /// The end of a journal of which `bytes` are the last and not all, or none when more of it has to be
    /// read: when no whole line begins in them.
    ///
    /// They can begin within a line, and the rest of a damaged one can look whole. So a line counts only
    /// when the line feed before it is among them.
    pub fn of_longer(mut bytes: Vec<u8>) -> Option<Self> {
        let first = bytes.iter().position(|byte| *byte == b'\n')? + 1;
        let mut start = bytes.len();
        for line in bytes[first..].split_inclusive(|byte| *byte == b'\n').rev() {
            start -= line.len();
            if Line::read(line.strip_suffix(b"\n").unwrap_or(line)).is_some() {
                return Some(Self(bytes.split_off(start)));
            }
        }
        None
    }
}

/// An entry has no text: its time is in no year a date is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the entry cannot be written")]
pub struct UnwritableEntry;

impl JournalEntry {
    /// The bytes to add at the end of the journal that ends with `end`: this entry as the next line,
    /// after a line feed when the last line has none. They are to be written at once.
    ///
    /// The journal is not checked: a line that does not hold is followed by one that shows it.
    ///
    /// # Errors
    /// [`UnwritableEntry`] when it has no text.
    pub fn next_line(
        &self,
        end: &JournalEnd,
        key: &JournalKey,
    ) -> Result<Vec<u8>, UnwritableEntry> {
        let entry = serde_json::to_vec(self).map_err(|_| UnwritableEntry)?;
        let mark = Mark::of(key, Role::Entry, last_mark(&end.0, key), &entry).to_string();
        let break_needed = end.0.last().is_some_and(|last| *last != b'\n');
        let line = [
            if break_needed { b"\n".as_slice() } else { b"" },
            BEFORE_MARK,
            mark.as_bytes(),
            BEFORE_ENTRY,
            &entry,
            AFTER_ENTRY,
            b"\n",
        ];
        Ok(line.concat())
    }
}

impl JournalReading {
    /// Reads `journal`, the whole of it, and checks it with its key. An empty one holds.
    pub fn verify(journal: &[u8], key: &JournalKey) -> Self {
        let mut entries = Vec::new();
        let mut last = None;
        let mut torn = None;
        // The first of the torn lines that no line after them has proven yet.
        let mut unproven = None;
        for (number, line) in (1..).zip(lines(journal)) {
            let Some(whole) = Line::read(line) else {
                unproven = unproven.or(Some(number));
                last = Some(Mark::of(key, Role::Torn, last, line));
                continue;
            };
            let Some(entry) = whole.entry_after(last, key) else {
                let chain = ChainState::Broken {
                    line: unproven.unwrap_or(number),
                };
                return Self { entries, chain };
            };
            entries.push(entry);
            last = Some(whole.mark);
            torn = torn.or(unproven.take());
        }
        let chain = torn
            .or(unproven)
            .map_or(ChainState::Holds, |line| ChainState::Torn { line });
        Self { entries, chain }
    }
}

/// The lines of a journal, the last one with or without its line feed.
fn lines(journal: &[u8]) -> impl DoubleEndedIterator<Item = &[u8]> {
    journal
        .split_inclusive(|byte| *byte == b'\n')
        .map(|line| line.strip_suffix(b"\n").unwrap_or(line))
}

/// The mark the next line is chained to. Only the lines since the last whole one are read for it.
fn last_mark(journal: &[u8], key: &JournalKey) -> Option<Mark> {
    let mut torn = Vec::new();
    let mut whole = None;
    for line in lines(journal).rev() {
        whole = Line::read(line);
        if whole.is_some() {
            break;
        }
        torn.push(line);
    }
    torn.into_iter()
        .rev()
        .fold(whole.map(|line| line.mark), |last, line| {
            Some(Mark::of(key, Role::Torn, last, line))
        })
}

/// A line of the form every whole line has. Whether it holds is not said by that.
struct Line<'a> {
    mark: Mark,
    entry: &'a [u8],
}

impl<'a> Line<'a> {
    /// The parts of `line`, or none when it was not written to its end. The beginning of a whole line is
    /// never a whole line: what stands in the place of the entry is then no complete JSON. An entry of a
    /// kind only a later build knows does not make a line a torn one.
    fn read(line: &'a [u8]) -> Option<Self> {
        let (mark, rest) = line
            .strip_prefix(BEFORE_MARK)?
            .split_at_checked(MARK_DIGITS)?;
        let entry = rest.strip_prefix(BEFORE_ENTRY)?.strip_suffix(AFTER_ENTRY)?;
        serde_json::from_slice::<IgnoredAny>(entry).ok()?;
        let mark = read_hex(std::str::from_utf8(mark).ok()?).ok()?;
        Some(Self {
            mark: Mark(mark),
            entry,
        })
    }

    /// The entry, when the key proves that it was written after the line with the mark `last`.
    fn entry_after(&self, last: Option<Mark>, key: &JournalKey) -> Option<JournalEntry> {
        mac(key, Role::Entry, last, self.entry)
            .verify_slice(&self.mark.0)
            .ok()?;
        serde_json::from_slice(self.entry).ok()
    }
}

/// What a mark is made for. It goes into the mark, so one made for a torn line is never that of an
/// entry.
#[derive(Clone, Copy)]
enum Role {
    Entry = 0,
    Torn = 1,
}

/// What authenticates a line and everything before it.
#[derive(Clone, Copy)]
struct Mark([u8; 32]);

impl Mark {
    fn of(key: &JournalKey, role: Role, last: Option<Self>, bytes: &[u8]) -> Self {
        Self(mac(key, role, last, bytes).finalize().into_bytes().into())
    }
}

impl std::fmt::Display for Mark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write_hex(f, &self.0)
    }
}

fn mac(key: &JournalKey, role: Role, last: Option<Mark>, bytes: &[u8]) -> Hmac<Sha256> {
    // A key shorter than a block of the hash is filled up with zeros, which is what HMAC does itself.
    let mut block = Zeroizing::new([0; 64]);
    block[..key.expose().len()].copy_from_slice(key.expose());
    let mut mac = Hmac::<Sha256>::new((&*block).into());
    mac.field(VERSION);
    mac.put(&[role as u8]);
    mac.option(last, |mac, last| mac.field(&last.0));
    mac.field(bytes);
    mac
}

impl Sink for Hmac<Sha256> {
    fn put(&mut self, bytes: &[u8]) {
        self.update(bytes);
    }
}
