//! The token a member stores for the outside tracker, and the scopes yw needs it to carry.

use std::fmt;

use thiserror::Error;
use zeroize::Zeroizing;

/// The longest token taken, in characters: far above any token GitHub issues, and short enough
/// that no body of a request carries more.
pub const MAX_TOKEN_CHARS: usize = 512;

/// The scopes a token that reports its scopes must carry: `repo` to read and write issues and pull
/// requests, `project` to write the board.
pub const NEEDED_SCOPES: [&str; 2] = ["repo", "project"];

/// A member's token for the outside tracker: 1 to [`MAX_TOKEN_CHARS`] ASCII letters, digits, `_`,
/// `-` and `.`, the characters every GitHub token is written in.
///
/// It never prints: `Debug` shows `***`, and there is no `Display` and no serialisation. The text
/// is reached only through [`TrackerToken::expose`], by the code that seals it or sends it to the
/// tracker, and its memory is wiped when it is dropped.
#[derive(Clone)]
pub struct TrackerToken(Zeroizing<String>);

/// Why a text is not a token. It never repeats the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TrackerTokenError {
    /// The text is empty, too long, holds a character no token is written in, or is not UTF-8.
    #[error(
        "a token is the token alone, as plain text: up to 512 letters, digits, '_', '-' or '.'"
    )]
    Malformed,
}

impl TrackerToken {
    /// The token `text` is, once the blanks around it are taken off.
    ///
    /// # Errors
    /// [`TrackerTokenError::Malformed`] when what is left is not the shape above.
    pub fn parse(text: &str) -> Result<Self, TrackerTokenError> {
        let token = text.trim();
        let shaped =
            (1..=MAX_TOKEN_CHARS).contains(&token.len()) && token.bytes().all(is_token_byte);
        if shaped {
            Ok(Self(Zeroizing::new(token.to_owned())))
        } else {
            Err(TrackerTokenError::Malformed)
        }
    }

    /// The token the bytes of a request's body are, as [`parse`](Self::parse) reads them.
    ///
    /// # Errors
    /// [`TrackerTokenError::Malformed`] when the bytes are not UTF-8 or not a token.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, TrackerTokenError> {
        let text = std::str::from_utf8(bytes).map_err(|_| TrackerTokenError::Malformed)?;
        Self::parse(text)
    }

    /// The token's text, for the code that seals it or sends it to the tracker.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

/// Whether a token may hold this byte.
const fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
}

impl fmt::Debug for TrackerToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TrackerToken(***)")
    }
}

/// The scopes of [`NEEDED_SCOPES`] a token lacks, in that order. A token that reports no scopes
/// (`None`, as a fine-grained token does) lacks none that can be told.
pub fn missing_scopes(reported: Option<&[String]>) -> Vec<&'static str> {
    let Some(reported) = reported else {
        return Vec::new();
    };
    NEEDED_SCOPES
        .into_iter()
        .filter(|needed| !reported.iter().any(|scope| scope == needed))
        .collect()
}

#[cfg(test)]
mod tests;
