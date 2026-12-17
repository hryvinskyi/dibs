//! Digests of files, and the hexadecimal text every fixed run of bytes is shown in.

use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use thiserror::Error;

/// Why a text is not the hexadecimal one of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("this is not {digits} lowercase hexadecimal digits")]
pub struct HexError {
    /// How many digits it takes.
    pub digits: usize,
}

/// Writes `bytes` in lowercase hexadecimal digits.
pub(crate) fn write_hex(f: &mut fmt::Formatter<'_>, bytes: &[u8]) -> fmt::Result {
    bytes.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
}

/// The bytes `text` writes: exactly two lowercase digits for each, so a value has one spelling.
pub(crate) fn read_hex<const N: usize>(text: &str) -> Result<[u8; N], HexError> {
    let wrong = HexError { digits: 2 * N };
    let (pairs, odd) = text.as_bytes().as_chunks::<2>();
    if pairs.len() != N || !odd.is_empty() {
        return Err(wrong);
    }
    let mut bytes = [0; N];
    for (byte, pair) in bytes.iter_mut().zip(pairs) {
        *byte = pair.iter().try_fold(0, |byte, digit| {
            let value = match digit {
                b'0'..=b'9' => digit - b'0',
                b'a'..=b'f' => digit - b'a' + 10,
                _ => return Err(wrong),
            };
            Ok(byte << 4 | value)
        })?;
    }
    Ok(bytes)
}

/// Implements the text and byte conversions of a fixed run of bytes shown in hexadecimal, given that
/// the type is a tuple struct over `[u8; $length]` that derives serde's `try_from` and `into` with
/// `String`.
macro_rules! hex_value {
    ($type:ident, $length:literal) => {
        impl $type {
            /// The value these bytes are.
            pub const fn from_bytes(bytes: [u8; $length]) -> Self {
                Self(bytes)
            }

            /// Its bytes.
            pub const fn as_bytes(&self) -> &[u8; $length] {
                &self.0
            }

            /// Reads it from its text.
            ///
            /// # Errors
            /// [`HexError`](crate::model::HexError) unless the text is exactly the one it is shown in.
            pub fn parse(text: &str) -> Result<Self, $crate::model::HexError> {
                $crate::model::digest::read_hex(text).map(Self)
            }
        }

        impl ::std::fmt::Display for $type {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                $crate::model::digest::write_hex(f, &self.0)
            }
        }

        impl ::std::fmt::Debug for $type {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                write!(f, "{}({self})", stringify!($type))
            }
        }

        impl ::std::convert::TryFrom<String> for $type {
            type Error = $crate::model::HexError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                Self::parse(&text)
            }
        }

        impl ::std::convert::From<$type> for String {
            fn from(value: $type) -> String {
                value.to_string()
            }
        }

        impl ::std::str::FromStr for $type {
            type Err = $crate::model::HexError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::parse(text)
            }
        }
    };
}

pub(crate) use hex_value;

/// The SHA-256 digest of a file's content, shown in 64 lowercase hexadecimal digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Digest([u8; 32]);

hex_value!(Digest, 32);

impl Digest {
    /// The digest of `content`. A reader that streams a file makes the same one with any SHA-256 and
    /// [`from_bytes`](Self::from_bytes).
    pub fn of(content: &[u8]) -> Self {
        Self(Sha256::digest(content).into())
    }
}
