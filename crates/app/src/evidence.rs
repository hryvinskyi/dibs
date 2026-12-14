//! The digest evidence is known by.

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use yw_domain::item::{Evidence, EvidenceDigest};

use crate::error::AppError;

/// The digest of evidence: the lowercase hexadecimal SHA-256 of its text, so the same text given
/// twice is known as the same evidence.
///
/// # Errors
/// [`AppError::Item`] if the digest written is not one the domain reads, which no text yields.
pub(crate) fn digest_of(evidence: &Evidence) -> Result<EvidenceDigest, AppError> {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(evidence.as_str().as_bytes()) {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(EvidenceDigest::parse(&hex)?)
}
