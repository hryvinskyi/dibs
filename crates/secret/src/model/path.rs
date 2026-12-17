//! Paths, as the text the person is shown and a rule is stored with.

use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::string_value;

/// A path from the root of a Unix file system: it starts with `/`, is at most
/// [`MAX_BYTES`](Self::MAX_BYTES) long, is UTF-8 and holds no NUL.
///
/// It is compared as text. Where a path is said to be a *real* one, whoever made it has followed
/// every link, `.` and `..` of it; the type cannot check that.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AbsolutePath(String);

/// Why a path is not taken. It never repeats the path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum AbsolutePathError {
    /// The path starts from a directory that is not named.
    #[error("a path must start with '/'")]
    Relative,
    /// The path is longer than any the system opens.
    #[error("a path has at most {max} bytes", max = AbsolutePath::MAX_BYTES)]
    TooLong,
    /// The path holds a NUL, which ends it for the system.
    #[error("a path holds no NUL")]
    Nul,
    /// The path is not UTF-8, so it could not be shown as it is.
    #[error("a path must be UTF-8 text")]
    NotText,
}

impl AbsolutePath {
    /// The longest path, in bytes.
    pub const MAX_BYTES: usize = 4096;

    /// Takes a path exactly as given.
    ///
    /// # Errors
    /// [`AbsolutePathError`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, AbsolutePathError> {
        if !value.starts_with('/') {
            Err(AbsolutePathError::Relative)
        } else if value.len() > Self::MAX_BYTES {
            Err(AbsolutePathError::TooLong)
        } else if value.contains('\0') {
            Err(AbsolutePathError::Nul)
        } else {
            Ok(Self(value.to_owned()))
        }
    }

    /// Takes a path the system gave.
    ///
    /// # Errors
    /// [`AbsolutePathError::NotText`] when it is not UTF-8: it is refused, never shown with characters
    /// replaced. Otherwise as [`parse`](Self::parse).
    pub fn from_path(path: &Path) -> Result<Self, AbsolutePathError> {
        Self::parse(path.to_str().ok_or(AbsolutePathError::NotText)?)
    }

    /// The path, for the system.
    pub fn as_path(&self) -> &Path {
        Path::new(&self.0)
    }
}

string_value!(AbsolutePath, AbsolutePathError);
