//! What moving a project between two servers needs from the world outside: the file it travels in,
//! written from the store of the server it leaves and read into the store of the server it comes to.

use std::io;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use thiserror::Error;

use yw_domain::ids::ProjectId;
use yw_domain::project::ProjectSlug;

use super::store::{StoreError, StoreResult, Tx};
use crate::records::ProjectRecord;

/// Why an export file could not be written or opened. Each message is the reason, for the operator;
/// the commands that help are named by the command line that asked.
#[derive(Debug, Error)]
pub enum ArchiveError {
    /// Something stands where the export is to be written.
    #[error("{} exists; an export never replaces a file, so name another one or move it away", .0.display())]
    TargetExists(PathBuf),
    /// There is no file to open.
    #[error("there is no file at {}", .0.display())]
    NoFile(PathBuf),
    /// The file is something else than one exported project.
    #[error("{} is not an export of a project", .0.display())]
    NotAnExport(PathBuf),
    /// The export was written by a version of yw newer than this one.
    #[error("{} was exported by a newer version of yw; upgrade this server, then import it again", .0.display())]
    Newer(PathBuf),
    /// The database has a table nobody decided what a move does with.
    #[error(
        "this version of yw does not know how to move the table '{table}', so nothing was copied; it is a fault of yw, not of your data"
    )]
    Unclassified {
        /// The table.
        table: String,
    },
    /// The file system refused the file.
    #[error("the file {} could not be read or written: {}", .0.display(), .1)]
    Io(PathBuf, #[source] io::Error),
    /// The database of this server or the one in the file failed.
    #[error("a database failed while the project was copied with the file {}", .0.display())]
    Store(PathBuf, #[source] StoreError),
}

/// The files projects travel in, over the database of this server: a project is written from it
/// and read into it.
#[async_trait]
pub trait ProjectArchives: Send + Sync {
    /// Starts a new file that will stand at `to`. Nothing stands at `to` until
    /// [`DepartingProject::finish`].
    ///
    /// # Errors
    /// [`ArchiveError::TargetExists`] when something stands there; [`ArchiveError::Io`] when the
    /// place cannot be written.
    async fn create(&self, to: &Path) -> Result<Box<dyn DepartingProject>, ArchiveError>;

    /// Opens the export at `from`, which is never written to, brought to this version's schema.
    ///
    /// # Errors
    /// The [`ArchiveError`] saying why the file is not one this version can import.
    async fn open(&self, from: &Path) -> Result<Box<dyn ArrivingProject>, ArchiveError>;
}

/// An export being written. Dropping it unfinished removes it.
#[async_trait]
pub trait DepartingProject: Send {
    /// Writes the project into it, as stored now, with no mark of having moved. It holds no write
    /// lock of the store it reads.
    ///
    /// # Errors
    /// [`ArchiveError`] when the project could not be read or the file not written.
    async fn write(&mut self, project: ProjectId) -> Result<(), ArchiveError>;

    /// Gives the file its name. It touches the file alone, never the store: the caller may hold a
    /// writing transaction of the store until it answers. When it answers an error, no file stands
    /// there that was not there before.
    ///
    /// # Errors
    /// [`ArchiveError::TargetExists`] when something stands there by now; [`ArchiveError::Io`]
    /// when the file could not be completed.
    async fn finish(self: Box<Self>) -> Result<Written, ArchiveError>;
}

/// A finished export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    /// Its size in bytes.
    pub bytes: u64,
}

/// An export opened to be imported.
#[async_trait]
pub trait ArrivingProject: Send + Sync {
    /// The project as it left: its id, slug and time of creation there.
    fn project(&self) -> &ProjectRecord;

    /// Opens a writing transaction of this server's store that also sees the export.
    ///
    /// # Errors
    /// [`StoreError::Backend`] when the store fails.
    async fn begin(&self) -> StoreResult<Box<dyn ArrivalTx>>;

    /// Lets go of the export, removing every copy made of it.
    async fn close(self: Box<Self>);
}

/// A writing transaction of the store a project comes to, which also sees the export.
#[async_trait]
pub trait ArrivalTx: Tx {
    /// The slug of the project here that has a yw token of the export; `None` when none has.
    async fn already_here(&mut self) -> StoreResult<Option<ProjectSlug>>;

    /// Copies everything that moves into `into`, a project already inserted here. The members'
    /// tracker tokens arrive as they left: sealed for the project's id there.
    async fn copy_rows(&mut self, into: ProjectId) -> StoreResult<()>;
}
