//! Taking the values of a run out of what its program wrote.
//!
//! The one who reads what comes back chose the program's arguments, so a value is looked for in every
//! spelling the usual tools give it, at every byte of the output:
//!
//! - as it is, or with any of its bytes percent-encoded, in digits of either case, and a space also as
//!   the `+` of a form;
//! - in hexadecimal, in digits of either case;
//! - in base64 of either alphabet, padded or not, alone or inside the encoding of something longer.
//!
//! The usual tools wrap hexadecimal and base64, so a line break may stand between any two characters of
//! those.
//!
//! **Base64 inside something longer.** Each character holds six bits, so a value that starts one or two
//! bytes into a group of three shares its first character with the byte before it, and it may share its
//! last one with the byte after it. A character is looked at by the bits of the value it holds, whatever
//! its other bits are, and it is replaced when it holds any. So no character that is left holds a bit
//! of the value, and what goes with it are at most four bits of either neighbour.
//!
//! **A whole value only.** A part of a value is not found, nor is a spelling that is not listed here.

use std::collections::BTreeMap;
use std::fmt;

use zeroize::Zeroizing;

use super::names::SecretName;
use super::run::{CapturedStream, ProgramOutput, RunValues, StreamEnd};
use super::value::SecretValue;
use crate::base64;

/// The most bytes one character of hexadecimal or base64 takes with the line break before it.
const CHARACTER_WITH_BREAK: usize = 3;

/// The bytes of one percent-encoded byte.
const PERCENT_ENCODED: usize = 3;

/// Takes the values of one run out of what its program wrote: `[secret <name>]` stands in the place of
/// each. It holds the values, which are wiped when it is dropped, and its `Debug` shows their names
/// only.
pub struct Redactor {
    /// In the order of their names: where two fit the same bytes, the first gives its name.
    sought: Vec<Sought>,
    /// How many bytes the longest spelling of any value takes.
    longest: usize,
}

/// One stream without the values. Only a [`Redactor`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrippedStream {
    bytes: Vec<u8>,
    end: StreamEnd,
}

impl StrippedStream {
    /// The bytes that are left, with a mark in the place of each value.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The same bytes, given away.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// How it came to its end.
    pub const fn end(&self) -> StreamEnd {
        self.end
    }
}

/// What a program wrote, without the values, its two streams apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrippedOutput {
    /// Its standard output.
    pub stdout: StrippedStream,
    /// Its standard error.
    pub stderr: StrippedStream,
}

impl Redactor {
    /// One that looks for `values`.
    pub fn new(values: &RunValues) -> Self {
        let by_name: BTreeMap<_, _> = values
            .iter()
            .map(|given| (&given.secret, &given.value))
            .collect();
        let sought: Vec<_> = by_name
            .into_iter()
            .map(|(name, value)| Sought::new(name, value))
            .collect();
        let longest = sought.iter().map(Sought::longest).max().unwrap_or(0);
        Self { sought, longest }
    }

    /// `output` without the values.
    ///
    /// Each occurrence is replaced by a mark. One inside another is part of it and has no mark of its
    /// own, and neither has one that overlaps another of the same secret; of two secrets that overlap
    /// both marks stand there, and no byte of either is left between them or after them.
    ///
    /// **What is left out at the end.** Where the room ran out, or a process left behind was still writing
    /// when the run ended, the last bytes can be the beginning of a value that was written as a whole,
    /// and nobody finds that. So the last bytes are left out, always as many as the longest spelling of
    /// the longest value takes. The number is fixed because the asker chooses what is written: a rule that
    /// looked whether the last bytes begin a value would tell them, guess by guess, how it begins.
    ///
    /// Of a stream that was only still held nothing is left out: all that was written is there. Where a
    /// process left behind writes a value in pieces, the last of them after the run ended, the first ones
    /// come back, as any part of a value does.
    ///
    /// A mark can be longer than what it replaces. The two streams together come out at no more than
    /// [`ProgramOutput::MAX_BYTES`]. What does not fit is dropped, never a piece of a mark, and the
    /// stream's room ran out. A stream that holds no value loses nothing to the other one's marks.
    pub fn strip(&self, output: &ProgramOutput) -> StrippedOutput {
        let most = ProgramOutput::MAX_BYTES;
        let stdout = self.strip_stream(
            &output.stdout,
            most.saturating_sub(output.stderr.bytes.len()),
        );
        let stderr = self.strip_stream(&output.stderr, most - stdout.bytes.len());
        StrippedOutput { stdout, stderr }
    }

    /// One stream without the values, in at most `room` bytes.
    fn strip_stream(&self, stream: &CapturedStream, room: usize) -> StrippedStream {
        let text = stream.bytes.as_slice();
        // The bytes left out are still searched: an occurrence may begin before them and end in them.
        let end = if stream.end.can_be_within_a_write() {
            text.len().saturating_sub(self.longest)
        } else {
            text.len()
        };
        let mut bytes = Vec::new();
        let mut covered = 0;
        let mut covered_by: Option<&Sought> = None;
        for at in 0..end {
            if let Some((sought, length)) = self.find(&text[at..])
                && at + length > covered
            {
                let goes_on =
                    at < covered && covered_by.is_some_and(|before| std::ptr::eq(before, sought));
                if !goes_on && !append(&mut bytes, &sought.mark, room) {
                    return StrippedStream {
                        bytes,
                        end: StreamEnd::RoomRanOut,
                    };
                }
                covered = at + length;
                covered_by = Some(sought);
            }
            if at >= covered && !append(&mut bytes, &text[at..=at], room) {
                return StrippedStream {
                    bytes,
                    end: StreamEnd::RoomRanOut,
                };
            }
        }
        StrippedStream {
            bytes,
            end: stream.end,
        }
    }

    /// The longest occurrence of a value that `text` starts with. A shorter one would leave the end of
    /// the longer one behind.
    fn find(&self, text: &[u8]) -> Option<(&Sought, usize)> {
        self.sought
            .iter()
            .filter_map(|sought| Some((sought, sought.length_in(text)?)))
            .reduce(|best, next| if next.1 > best.1 { next } else { best })
    }
}

impl fmt::Debug for Redactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<_> = self.sought.iter().map(|sought| &sought.name).collect();
        f.debug_tuple("Redactor").field(&names).finish()
    }
}

/// Adds `piece` to `bytes`, unless it would pass `room`.
fn append(bytes: &mut Vec<u8>, piece: &[u8], room: usize) -> bool {
    let fits = bytes.len() + piece.len() <= room;
    if fits {
        bytes.extend_from_slice(piece);
    }
    fits
}

/// A value with what it is looked for by.
struct Sought {
    name: SecretName,
    mark: Vec<u8>,
    value: SecretValue,
    /// Hexadecimal, and base64 from each of the three places in a group.
    spellings: [Spelling; 4],
}

impl Sought {
    fn new(name: &SecretName, value: &SecretValue) -> Self {
        let bytes = value.expose().as_bytes();
        Self {
            name: name.clone(),
            mark: format!("[secret {name}]").into_bytes(),
            value: value.clone(),
            spellings: [
                Spelling::hexadecimal(bytes),
                Spelling::base64(bytes, 0),
                Spelling::base64(bytes, 1),
                Spelling::base64(bytes, 2),
            ],
        }
    }

    /// How many bytes its longest spelling takes.
    fn longest(&self) -> usize {
        self.spellings
            .iter()
            .map(|spelling| (spelling.characters.len() + spelling.padding) * CHARACTER_WITH_BREAK)
            .chain([self.value.expose().len() * PERCENT_ENCODED])
            .max()
            .unwrap_or(0)
    }

    /// How many bytes the longest spelling takes that `text` starts with, if it starts with one.
    fn length_in(&self, text: &[u8]) -> Option<usize> {
        self.spellings
            .iter()
            .filter_map(|spelling| spelling.length_in(text))
            .chain(percent_encoded_length(self.value.expose().as_bytes(), text))
            .max()
    }
}

/// How many bytes `value` takes at the start of `text`, each of its bytes as it is or percent-encoded.
/// `%25` is a percent sign encoded or a percent sign as it is before two digits of the value, so where
/// both fit, both are followed.
fn percent_encoded_length(value: &[u8], text: &[u8]) -> Option<usize> {
    let mut ends = vec![];
    for (number, byte) in value.iter().enumerate() {
        let before = if number == 0 { &[0][..] } else { &ends };
        let mut next: Vec<_> = before
            .iter()
            .flat_map(|at| spellings_of(*byte, &text[*at..]).map(move |length| at + length))
            .collect();
        if next.is_empty() {
            return None;
        }
        next.sort_unstable();
        next.dedup();
        ends = next;
    }
    ends.last().copied()
}

/// How many bytes `byte` takes at the start of `text`, for each way it can stand there.
fn spellings_of(byte: u8, text: &[u8]) -> impl Iterator<Item = usize> {
    let plain = text
        .first()
        .is_some_and(|first| *first == byte || (byte == b' ' && *first == b'+'));
    let encoded = match text {
        [b'%', high, low, ..] => hex_digit(*high)
            .zip(hex_digit(*low))
            .is_some_and(|(high, low)| high << 4 | low == byte),
        _ => false,
    };
    [(plain, 1), (encoded, PERCENT_ENCODED)]
        .into_iter()
        .filter_map(|(fits, length)| fits.then_some(length))
}

/// A value in characters that each hold a few of its bits.
struct Spelling {
    /// For each character which of its bits are the value's, and what those are.
    characters: Zeroizing<Vec<[u8; 2]>>,
    /// The bits a character stands for, if it is one of the alphabet.
    bits: fn(u8) -> Option<u8>,
    /// How many `=` follow when nothing else is encoded after the value.
    padding: usize,
}

impl Spelling {
    fn hexadecimal(value: &[u8]) -> Self {
        Self {
            characters: characters(value, 0, 4),
            bits: hex_digit,
            padding: 0,
        }
    }

    /// Base64 of something longer in which the value starts `before` bytes into a group of three.
    fn base64(value: &[u8], before: usize) -> Self {
        Self {
            characters: characters(value, before, 6),
            bits: base64_digit,
            padding: (3 - (before + value.len()) % 3) % 3,
        }
    }

    /// How many bytes it takes at the start of `text`, if it is there.
    fn length_in(&self, text: &[u8]) -> Option<usize> {
        let mut end = 0;
        for [held, expected] in self.characters.iter() {
            let at = if end == 0 { 0 } else { after_break(text, end) };
            let bits = (self.bits)(*text.get(at)?)?;
            if bits & held != *expected {
                return None;
            }
            end = at + 1;
        }
        // The padding is part of it only when all of it is there.
        let padded = (0..self.padding).try_fold(end, |end, _| {
            let at = after_break(text, end);
            (text.get(at) == Some(&b'=')).then_some(at + 1)
        });
        Some(padded.unwrap_or(end))
    }
}

/// The characters of `width` bits that hold a bit of `value` where `before` other bytes go before it.
fn characters(value: &[u8], before: usize, width: usize) -> Zeroizing<Vec<[u8; 2]>> {
    let start = before * 8;
    let end = start + value.len() * 8;
    let character = |number: usize| {
        (number * width..(number + 1) * width).fold([0, 0], |[held, bits], at| {
            let bit = at
                .checked_sub(start)
                .and_then(|at| Some(value.get(at / 8)? >> (7 - at % 8) & 1));
            [
                held << 1 | u8::from(bit.is_some()),
                bits << 1 | bit.unwrap_or(0),
            ]
        })
    };
    // Made once at its full size: a list that grows leaves copies behind that nothing wipes.
    let numbers = start / width..end.div_ceil(width);
    let mut characters = Zeroizing::new(Vec::with_capacity(numbers.len()));
    characters.extend(numbers.map(character));
    characters
}

/// Where `text` goes on from `at`, behind a line break when one stands there.
fn after_break(text: &[u8], at: usize) -> usize {
    match text.get(at..) {
        Some([b'\r', b'\n', ..]) => at + 2,
        Some([b'\n', ..]) => at + 1,
        _ => at,
    }
}

fn hex_digit(character: u8) -> Option<u8> {
    char::from(character)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

/// The six bits of a character of base64, in either alphabet.
fn base64_digit(character: u8) -> Option<u8> {
    let standard = match character {
        b'-' => b'+',
        b'_' => b'/',
        other => other,
    };
    base64::value(standard).and_then(|bits| u8::try_from(bits).ok())
}

#[cfg(test)]
mod tests;
