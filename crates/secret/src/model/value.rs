//! What must not be read: the values of secrets and the vault's own keys.

use std::fmt;

use thiserror::Error;
use zeroize::Zeroizing;

/// The value of a secret: one line of 1 to [`MAX_BYTES`](Self::MAX_BYTES) bytes of text.
///
/// It never prints: `Debug` shows `***`, and there is no `Display` and no serialisation, so no
/// message and no log line can hold one by being derived. The text is reached only through
/// [`expose`](Self::expose), and its memory is wiped when it is dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretValue(Zeroizing<String>);

/// Why a text is not taken as a value. It never repeats the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SecretValueError {
    /// There is no text.
    #[error("a value is not empty")]
    Empty,
    /// There is more than a program could be given through a pipe at once.
    #[error("a value has at most {max} bytes", max = SecretValue::MAX_BYTES)]
    TooLong,
    /// The text holds a line feed or a carriage return.
    #[error("a value is one line")]
    LineBreak,
    /// The text holds a NUL, which would end it inside an environment variable.
    #[error("a value holds no NUL")]
    Nul,
}

impl SecretValue {
    /// The longest value, in bytes.
    pub const MAX_BYTES: usize = 8192;

    /// Takes a copy of a value exactly as typed: spaces around it are part of it. Wiping `text` is the
    /// caller's.
    ///
    /// # Errors
    /// [`SecretValueError`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, SecretValueError> {
        if text.is_empty() {
            Err(SecretValueError::Empty)
        } else if text.len() > Self::MAX_BYTES {
            Err(SecretValueError::TooLong)
        } else if text.contains(['\n', '\r']) {
            Err(SecretValueError::LineBreak)
        } else if text.contains('\0') {
            Err(SecretValueError::Nul)
        } else {
            Ok(Self(Zeroizing::new(text.to_owned())))
        }
    }

    /// The value's text, for the code that stores it, gives it to the program or strips it from the
    /// program's output.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretValue(***)")
    }
}

/// Defines a key of 32 bytes that never prints and is wiped when dropped.
macro_rules! key_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq)]
        pub struct $name(Zeroizing<[u8; 32]>);

        impl $name {
            /// The key these random bytes are.
            pub fn from_bytes(bytes: [u8; 32]) -> Self {
                Self(Zeroizing::new(bytes))
            }

            /// Its bytes, for the code that uses the key.
            pub fn expose(&self) -> &[u8; 32] {
                &self.0
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(***)"))
            }
        }
    };
}

key_type!(
    /// The key each line of the journal is authenticated with.
    JournalKey
);
key_type!(
    /// The key private output is sealed under. A fresh one is taken whenever a secret is set.
    OutputKey
);

#[cfg(test)]
mod tests;
