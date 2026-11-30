//! Confirming a channel: the one-time code sent to it, and how long and how often it may be tried.

use std::fmt;

use thiserror::Error;
use time::{Duration, OffsetDateTime};

/// How many characters a confirmation code has.
pub const CODE_LEN: usize = 10;

/// The characters a confirmation code is written in: A to Z without I and O, then 2 to 9, so no
/// two of them are mistaken for each other. Thirty-two symbols, five bits each.
pub const CODE_ALPHABET: [u8; 32] = *b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// The bits of a value that pick its character.
const SYMBOL_BITS: u8 = 0b1_1111;

/// How long a confirmation code may be entered after it was made.
pub const CONFIRM_FOR: Duration = Duration::minutes(15);

/// How many wrong codes end a pending channel.
pub const CONFIRM_TRIES: u32 = 5;

/// A one-time code that confirms a channel: [`CODE_LEN`] characters of [`CODE_ALPHABET`]. It is a
/// secret while it is valid, so its `Debug` hides it and it has no `Display`; [`ConfirmCode::expose`]
/// gives its text to the one place that sends or hashes it.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfirmCode(String);

/// Why a text is not a confirmation code.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfirmCodeError {
    /// Not ten characters of the code's alphabet.
    #[error("a confirmation code is the 10 letters and digits dibs sent you")]
    Malformed,
}

impl ConfirmCode {
    /// Reads a code as a member typed it, in either case.
    ///
    /// # Errors
    /// [`ConfirmCodeError::Malformed`] for any other character or length.
    pub fn parse(text: &str) -> Result<Self, ConfirmCodeError> {
        let upper = text.to_ascii_uppercase();
        let valid = upper.chars().count() == CODE_LEN
            && upper.bytes().all(|byte| CODE_ALPHABET.contains(&byte));
        valid
            .then_some(Self(upper))
            .ok_or(ConfirmCodeError::Malformed)
    }

    /// The code whose characters the low five bits of each value pick, in order. A value drawn
    /// uniformly from a range whose size is a multiple of 32 gives a uniform character, so ten such
    /// values give a code of 50 bits.
    pub fn from_values(values: [u8; CODE_LEN]) -> Self {
        Self(
            values
                .iter()
                .map(|value| char::from(CODE_ALPHABET[usize::from(value & SYMBOL_BITS)]))
                .collect(),
        )
    }

    /// The code's text.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ConfirmCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

/// A channel waiting for its code: when the code stops being valid, and how many wrong codes were
/// entered for it so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingConfirm {
    /// When the code stops being valid.
    pub expires_at: OffsetDateTime,
    /// The wrong codes entered so far.
    pub tries_used: u32,
}

/// Why a code does not confirm a pending channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ConfirmRefused {
    /// The code is no longer valid, right or wrong.
    #[error("that code has expired; ask for a new one")]
    Expired,
    /// The code is wrong and no try is left: the pending channel ends.
    #[error("that code is wrong and no try is left; set the channel again for a new code")]
    Exhausted,
    /// The code is wrong.
    #[error("that code is wrong; tries left: {left}")]
    Wrong {
        /// The tries left after this one.
        left: u32,
    },
}

/// Decides whether a code confirms a pending channel at `now`, given whether it matches the
/// channel's code. A code is valid until `expires_at`, and from then on refused whether it matches
/// or not. A wrong code uses one of [`CONFIRM_TRIES`] tries; the one that uses the last ends the
/// pending channel.
///
/// # Errors
/// [`ConfirmRefused::Expired`] at or after the expiry; [`ConfirmRefused::Exhausted`] for a wrong
/// code that leaves no try; [`ConfirmRefused::Wrong`] with the tries left otherwise.
pub fn decide_confirm(
    pending: &PendingConfirm,
    matches: bool,
    now: OffsetDateTime,
) -> Result<(), ConfirmRefused> {
    if now >= pending.expires_at {
        return Err(ConfirmRefused::Expired);
    }
    if matches {
        return Ok(());
    }
    let left = CONFIRM_TRIES.saturating_sub(pending.tries_used.saturating_add(1));
    if left == 0 {
        Err(ConfirmRefused::Exhausted)
    } else {
        Err(ConfirmRefused::Wrong { left })
    }
}

/// Whether a message sent at `sent_at` can still carry a code valid at `now`. A code is made no
/// later than the message that carries it and expires [`CONFIRM_FOR`] after it was made, so once
/// that long has passed since the message was sent its code is refused, however late it was made;
/// [`decide_confirm`] refuses at the expiry itself, and so does this. A message dated after `now`,
/// by a clock that runs ahead, is never too old.
pub fn message_can_carry_a_code(sent_at: OffsetDateTime, now: OffsetDateTime) -> bool {
    now - sent_at < CONFIRM_FOR
}
