//! The mark that tells an export from every other database, read without opening the file as one.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// The `application_id` an export has: `YWEX` in ASCII.
pub(super) const EXPORT: i32 = 0x5957_4558;

/// What every SQLite database starts with.
const MAGIC: &[u8] = b"SQLite format 3\0";

/// How much of a file [`is_marked`] looks at: the start of a database's header up to the end of
/// its `application_id`, which is the four bytes before.
pub(super) const HEADER: u64 = 72;

/// Whether a file that starts with `header` is a database with the mark of an export.
pub(super) fn is_marked(header: &[u8]) -> bool {
    header.starts_with(MAGIC) && header.get(68..72) == Some(&EXPORT.to_be_bytes()[..])
}

/// Whether the file at `path` is a project exported to be imported by another server, and not a
/// whole database of one.
///
/// # Errors
/// The failure to read the file.
pub fn is_export(path: &Path) -> io::Result<bool> {
    let mut header = Vec::new();
    File::open(path)?.take(HEADER).read_to_end(&mut header)?;
    Ok(is_marked(&header))
}
