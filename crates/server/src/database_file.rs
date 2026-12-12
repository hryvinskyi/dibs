//! The database file the server opens for the file its configuration names.
//!
//! The configured file is opened as it is named, with one exception: when it is named `yw.db` and
//! does not exist, while `dibs.db`, the program's older name for its database, sits beside it, the
//! server opens `dibs.db`. A server upgraded on its data directory goes on serving its data that
//! way, and an older server started on the same directory opens the same file. Nothing renames,
//! moves or copies a database file, and a new database is only ever created under the configured
//! name. A file named after the program therefore has a second name beside it, the program's other
//! name, under which the same database may be served.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use yw_domain::program::{self, InUse};

/// The extension of a database file named after the program.
const EXTENSION: &str = "db";

/// The database file in use for a configured one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseFile {
    /// The file the server opens, and holds while it serves.
    pub served: PathBuf,
    /// The configured file it is served in place of, when that one does not exist and the file
    /// under the older name beside it does.
    pub in_place_of: Option<PathBuf>,
}

impl DatabaseFile {
    /// The file in use for `configured`, `exists` telling which files exist.
    pub fn in_use(configured: &Path, exists: impl Fn(&Path) -> bool) -> Self {
        if configured.file_name() != Some(file_name(program::NAME).as_ref()) {
            return Self {
                served: configured.to_owned(),
                in_place_of: None,
            };
        }
        let older = configured.with_file_name(file_name(program::OLDER_NAME));
        let served =
            InUse::of(exists(configured), exists(&older)).pick(configured.to_owned(), older);
        let in_place_of = (served != configured).then(|| configured.to_owned());
        Self {
            served,
            in_place_of,
        }
    }

    /// The database's file under the program's other name beside `database`, when `database` is
    /// named after the program: `dibs.db` beside `yw.db` and `yw.db` beside `dibs.db`; none for a
    /// file of any other name.
    pub fn other_name(database: &Path) -> Option<PathBuf> {
        let [own, older] = program::NAMES.map(file_name);
        let name = database.file_name()?;
        let other = if name == OsStr::new(&own) {
            older
        } else if name == OsStr::new(&older) {
            own
        } else {
            return None;
        };
        Some(database.with_file_name(other))
    }

    /// Logs, when the file served stands in for the configured one, which file is served.
    pub fn announce(&self) {
        if let Some(configured) = &self.in_place_of {
            tracing::info!(
                database = %self.served.display(),
                configured = %configured.display(),
                "the configured database does not exist; the one beside it under the older name is served"
            );
        }
    }
}

/// The file name of a database named after `name`.
fn file_name(name: &str) -> String {
    format!("{name}.{EXTENSION}")
}

#[cfg(test)]
mod tests;
