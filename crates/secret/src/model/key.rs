//! The key of an operation: what a person approved, as one digest.

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::bound::{BoundFile, BoundUse, Fixed};
use super::digest::hex_value;
use super::encoding::Sink;

/// What the bytes of a key start with. Another encoding takes another version, so that a key of one
/// is never a key of the other.
const VERSION: &[u8] = b"yw-secret operation v1";

/// What makes an operation the one a person approved: two uses have the same key only when they run
/// the same thing.
///
/// It is the SHA-256 of these parts in this order, each number, field, list and option written as the
/// vault's document writes them: 8 bytes, highest first, for a number; a field or a list after the
/// number of its bytes or items; a byte 0 or 1 before what may be missing.
///
/// 1. the field `yw-secret operation v1`;
/// 2. the program: the field of its real path and the field of its digest's 32 bytes;
/// 3. the option of the interpreter: its path and digest alike, then the option of its argument;
/// 4. the list of the fixed arguments: the text as given, then the option of the file it names, with
///    path and digest;
/// 5. a byte that is 1 when other arguments may follow, else 0;
/// 6. the real path of the folder;
/// 7. the list of the variables in the order of their names, each with its secret's name;
/// 8. the list of the bound files in the order of their paths, each with path and digest.
///
/// How values are delivered and where output goes are no part of it: those are what a rule permits.
/// Rules are stored under these keys, so the encoding is a stored format.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OperationKey([u8; 32]);

hex_value!(OperationKey, 32);

impl OperationKey {
    /// The key of `bound`.
    pub fn of(bound: &BoundUse) -> Self {
        let mut hash = Sha256::new();
        hash.field(VERSION);
        write_file(&mut hash, bound.program());
        hash.option(
            bound.script().map(|script| &script.interpreter),
            |hash, interpreter| {
                write_file(hash, &interpreter.file);
                hash.option(interpreter.argument.as_ref(), |hash, argument| {
                    hash.field(argument.as_bytes());
                });
            },
        );
        hash.list(bound.fixed_arguments().iter(), |hash, argument| {
            hash.field(argument.text().as_bytes());
            hash.option(argument.file(), write_file);
        });
        hash.put(&[u8::from(bound.fixed() != Fixed::All)]);
        hash.field(bound.folder().as_str().as_bytes());
        hash.list(bound.mappings().iter(), |hash, (variable, secret)| {
            hash.field(variable.as_str().as_bytes());
            hash.field(secret.as_str().as_bytes());
        });
        hash.list(bound.bound().iter(), write_file);
        Self(hash.finalize().into())
    }
}

/// Writes a file: its path and its digest.
fn write_file(hash: &mut Sha256, file: &BoundFile) {
    hash.field(file.real_path.as_str().as_bytes());
    hash.field(file.digest.as_bytes());
}

#[cfg(test)]
mod tests;
