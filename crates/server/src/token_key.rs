//! The key members' tracker tokens are encrypted under: 32 bytes in the file `YW_TOKEN_KEY_FILE`
//! names, readable by its owner alone, read once at start-up. Without the variable the server keeps
//! no tokens and says why; a file that breaks a rule stops the server before the database is
//! opened, naming the file and the rule. An import of a project reads it the same way, and with it
//! the key file of the server the project comes from, which `--source-key` names.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use thiserror::Error;
use zeroize::Zeroizing;

use yw_app::ports::{TokenTools, TokenVerifier, TrackerOff, TrackerTokens};
use yw_token_cipher::{KEY_BYTES, OsNonces, TokenKey, XChaChaSealer};

/// What named a key file, as an operator writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedBy {
    /// The variable that names this server's own key.
    Variable,
    /// The option of an import that names the key of the server the project comes from.
    SourceKeyOption,
}

impl fmt::Display for NamedBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Variable => "YW_TOKEN_KEY_FILE",
            Self::SourceKeyOption => "--source-key",
        })
    }
}

/// Why the key file cannot be used. Each sentence names the file, what named it and the rule it
/// breaks, never a byte of it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TokenKeyError {
    /// The file cannot be opened or read.
    #[error("the token key file {} named by {named_by} cannot be read: {reason}", path.display())]
    Unreadable {
        /// The file.
        path: PathBuf,
        /// What named it.
        named_by: NamedBy,
        /// What the system answered.
        reason: String,
    },
    /// The file is not exactly 32 bytes.
    #[error(
        "the token key file {} named by {named_by} holds {length} bytes; a token key is exactly 32 bytes, such as head -c 32 /dev/urandom writes",
        path.display()
    )]
    Length {
        /// The file.
        path: PathBuf,
        /// What named it.
        named_by: NamedBy,
        /// Its length.
        length: u64,
    },
    /// Others than its owner may read or write the file.
    #[error(
        "the token key file {} named by {named_by} may be read or written by others (mode {mode:o}); a token key is readable by its owner alone: chmod 600 it",
        path.display(),
        mode = mode & 0o777
    )]
    Exposed {
        /// The file.
        path: PathBuf,
        /// What named it.
        named_by: NamedBy,
        /// Its mode.
        mode: u32,
    },
}

/// Whether a key file of `length` bytes and of `mode` (`None` where the system keeps no modes) may
/// be used.
///
/// # Errors
/// [`TokenKeyError::Length`] unless it is exactly 32 bytes; [`TokenKeyError::Exposed`] when its
/// group or others may read or write it.
pub fn check(
    path: &Path,
    named_by: NamedBy,
    length: usize,
    mode: Option<u32>,
) -> Result<(), TokenKeyError> {
    let length = u64::try_from(length).unwrap_or(u64::MAX);
    check_length(path, named_by, length)?;
    match mode {
        Some(mode) if mode & 0o077 != 0 => Err(TokenKeyError::Exposed {
            path: path.to_owned(),
            named_by,
            mode,
        }),
        _ => Ok(()),
    }
}

fn check_length(path: &Path, named_by: NamedBy, length: u64) -> Result<(), TokenKeyError> {
    if length == KEY_BYTES as u64 {
        Ok(())
    } else {
        Err(TokenKeyError::Length {
            path: path.to_owned(),
            named_by,
            length,
        })
    }
}

/// The key in the file at `path`, which `named_by` named.
///
/// # Errors
/// [`TokenKeyError`] naming the file, what named it and what is wrong with it.
pub fn load(path: &Path, named_by: NamedBy) -> Result<TokenKey, TokenKeyError> {
    let unreadable = |error: std::io::Error| TokenKeyError::Unreadable {
        path: path.to_owned(),
        named_by,
        reason: error.kind().to_string(),
    };
    let file = File::open(path).map_err(unreadable)?;
    let metadata = file.metadata().map_err(unreadable)?;
    check_length(path, named_by, metadata.len())?;
    check(path, named_by, KEY_BYTES, mode_of(&metadata))?;
    let mut bytes = Zeroizing::new(Vec::with_capacity(KEY_BYTES + 1));
    file.take(KEY_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    check_length(path, named_by, bytes.len() as u64)?;
    TokenKey::from_bytes(&bytes).map_err(|_| TokenKeyError::Length {
        path: path.to_owned(),
        named_by,
        length: bytes.len() as u64,
    })
}

#[cfg(unix)]
fn mode_of(metadata: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(metadata.permissions().mode())
}

#[cfg(not(unix))]
fn mode_of(_metadata: &std::fs::Metadata) -> Option<u32> {
    None
}

/// Whether the server keeps members' tracker tokens: under `key`, checked with `verifier`, when
/// both are there. The log says which, and why.
pub fn tracker_tokens(
    key: Option<TokenKey>,
    verifier: Option<Arc<dyn TokenVerifier>>,
) -> TrackerTokens {
    match (key, verifier) {
        (None, _) => {
            tracing::info!(
                "members' GitHub tokens are not kept; set YW_TOKEN_KEY_FILE to the file of a 32-byte key to keep them"
            );
            TrackerTokens::Off(TrackerOff::NoKey)
        }
        (Some(_), None) => {
            tracing::warn!(
                "members' GitHub tokens are not kept; this build of the server cannot check a token with GitHub"
            );
            TrackerTokens::Off(TrackerOff::NoVerifier)
        }
        (Some(key), Some(verifier)) => {
            tracing::info!(key_id = %key.id(), "members' GitHub tokens are kept");
            TrackerTokens::On(TokenTools {
                sealer: Arc::new(XChaChaSealer::new(key, Arc::new(OsNonces))),
                verifier,
            })
        }
    }
}

#[cfg(test)]
mod tests;
