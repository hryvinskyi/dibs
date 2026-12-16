//! The files a patch of Codex's `apply_patch` tool names.

use std::path::PathBuf;

/// The headers that open the section of one file.
const FILE_HEADERS: [&str; 3] = ["*** Add File: ", "*** Delete File: ", UPDATE];

/// The header of a file that is changed in place, whose lines are then hunks.
const UPDATE: &str = "*** Update File: ";

/// The header, inside an updated file's section, of the path the file moves to.
const MOVE: &str = "*** Move to: ";

/// Every file `patch` adds, deletes, updates or moves to, in its order.
///
/// Codex reads a header with spaces around it, except among an update's hunks, where a leading
/// space marks a line of the file that stays as it is, even one that reads like a header.
pub fn files(patch: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut updating = false;
    for raw in patch.lines() {
        let line = if updating { raw.trim_end() } else { raw.trim() };
        let named = FILE_HEADERS
            .iter()
            .find_map(|header| line.strip_prefix(header).map(|path| (*header, path)));
        if let Some((header, path)) = named {
            updating = header == UPDATE;
            files.push(PathBuf::from(path));
        } else if updating && let Some(path) = line.strip_prefix(MOVE) {
            files.push(PathBuf::from(path));
        }
    }
    files
}
