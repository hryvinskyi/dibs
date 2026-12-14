//! Where the embedding model's files are, and how many threads its work may take.

use std::num::NonZeroUsize;
use std::path::PathBuf;

use super::ConfigError;

/// The local embedding model, when it is configured (`YW_EMBED_MODEL_DIR`, `YW_EMBED_THREADS`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbedConfig {
    /// The directory holding the model's files.
    pub dir: PathBuf,
    /// How many threads the model's work takes; half the cores when not set.
    pub threads: Option<NonZeroUsize>,
}

/// The model's configuration, `None` when `YW_EMBED_MODEL_DIR` is not set: items are then matched
/// by their words alone.
///
/// # Errors
/// [`ConfigError::Invalid`] when `YW_EMBED_THREADS` is not a whole number of at least one;
/// [`ConfigError::Missing`] when it is set without `YW_EMBED_MODEL_DIR`.
pub(super) fn parse_embed(
    get: &impl Fn(&str) -> Option<String>,
) -> Result<Option<EmbedConfig>, ConfigError> {
    let threads = get("YW_EMBED_THREADS")
        .map(|text| {
            text.trim()
                .parse::<NonZeroUsize>()
                .map_err(|_| ConfigError::Invalid {
                    var: "YW_EMBED_THREADS",
                    reason: "it is a whole number of at least 1".to_owned(),
                })
        })
        .transpose()?;
    match get("YW_EMBED_MODEL_DIR") {
        Some(dir) => Ok(Some(EmbedConfig {
            dir: PathBuf::from(dir.trim()),
            threads,
        })),
        None if threads.is_some() => Err(ConfigError::Missing {
            var: "YW_EMBED_MODEL_DIR",
            hint: "YW_EMBED_THREADS needs the directory of the embedding model's files",
        }),
        None => Ok(None),
    }
}
