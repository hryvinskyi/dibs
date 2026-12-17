//! The folders of one run.

use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use yw_secret::model::{Digest, RunId};
use yw_secret::ports::{LaunchError, Random};

use crate::directory::SharedTemporary;
use crate::files::{self, MOST_BYTES};
use crate::{HostError, Places, PrivateDirectory};

use super::not_started;

/// The folders of one run: one among those of all runs, for the copies of what it runs, and one among the
/// temporary files of every user, which is its `TMPDIR`. A socket has to fit in there, whose path may have
/// 104 bytes on macOS, and the place of the copies takes most of that.
///
/// Both are deleted when this is dropped. The first is made before the other and deleted after it, so a
/// process that ends in between leaves the id of every run that may have left something. What cannot be
/// deleted is left for the next [`clear`].
pub(super) struct RunFolder {
    runs: PrivateDirectory,
    shared: SharedTemporary,
    id: RunId,
    copies: PrivateDirectory,
    temporary: PathBuf,
    made: usize,
}

/// Deletes what runs of an earlier process left among `runs`, and their temporary files. Another name is
/// no run's, so nothing is deleted for it among the files of every user.
pub(super) fn clear(runs: &PrivateDirectory) -> Result<(), HostError> {
    let shared = SharedTemporary::open()?;
    runs.clear(
        |name| match name.to_str().and_then(|name| RunId::parse(name).ok()) {
            Some(id) => shared.remove(&temporary_name(id)),
            None => Ok(()),
        },
    )
}

/// The name of the folder for the temporary files of the run whose folders have this `id`. It is drawn for
/// them, and is not the id the run is reported under.
fn temporary_name(id: RunId) -> String {
    format!("yw-{id}")
}

/// A copy, for this user to read alone.
pub(super) struct Copied {
    pub(super) path: PathBuf,
    pub(super) digest: Digest,
    pub(super) length: u64,
}

impl RunFolder {
    pub(super) fn make(places: &Places, random: &dyn Random) -> Result<Self, LaunchError> {
        let mut id = [0; 8];
        random.fill(&mut id).map_err(not_started)?;
        let id = RunId::from_bytes(id);
        let name = id.to_string();
        let shared = SharedTemporary::open().map_err(not_started)?;
        let runs = places.open_runs().map_err(not_started)?;
        let copies = runs.make_subdirectory(&name).map_err(not_started)?;
        match shared.make(&temporary_name(id)) {
            Ok(temporary) => Ok(Self {
                temporary: temporary.path().to_owned(),
                runs,
                shared,
                id,
                copies,
                made: 0,
            }),
            Err(error) => {
                // What stands there is not this run's, so it stays.
                let _ = runs.remove_tree(&name);
                Err(not_started(error))
            }
        }
    }

    /// The program's own folder for temporary files.
    pub(super) fn temporary(&self) -> &Path {
        &self.temporary
    }

    /// Copies `source`, which stands at `original`, and gives none when it has no end. The copy keeps
    /// the file's name, which can say what the file is, and whether it may be run.
    pub(super) fn copy(
        &mut self,
        source: &File,
        original: &Path,
    ) -> Result<Option<Copied>, LaunchError> {
        let name = original
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("file");
        let place = self
            .copies
            .make_subdirectory(&self.made.to_string())
            .map_err(not_started)?;
        self.made += 1;
        let mut copy = place.create(name).map_err(not_started)?;
        let written =
            files::digest(source, MOST_BYTES, |part| copy.write_all(part)).and_then(|read| {
                let may_run = source.metadata()?.permissions().mode() & 0o111 != 0;
                let rights = if may_run { 0o500 } else { 0o400 };
                copy.set_permissions(Permissions::from_mode(rights))?;
                // As it is found from the root without a link, which is how it is looked for again.
                let path = fs::canonicalize(place.path())?.join(name);
                Ok(read.map(|(digest, length)| Copied {
                    path,
                    digest,
                    length,
                }))
            });
        written.map_err(|error: io::Error| not_started(error))
    }
}

impl Drop for RunFolder {
    fn drop(&mut self) {
        if self.shared.remove(&temporary_name(self.id)).is_ok() {
            let _ = self.runs.remove_tree(&self.id.to_string());
        }
    }
}
