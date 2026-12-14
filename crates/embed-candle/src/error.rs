//! Why the model could not be loaded, and why it could not embed texts. The texts are for the
//! operator's log.

use std::error::Error;
use std::io;

use thiserror::Error;

use yw_app::ports::{ModelIdError, VectorError};

/// Why the model could not be loaded from a directory.
#[derive(Debug, Error)]
pub enum LoadError {
    /// One or more of its files are missing, unreadable or not the files the model was built for.
    #[error("the model directory cannot be used: {}", describe(.0))]
    Files(Vec<FileFault>),
    /// A file is the expected one, and the model could still not be built from it.
    #[error("{file} in the model directory could not be loaded")]
    Invalid {
        /// The file.
        file: &'static str,
        /// Why.
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    /// The thread pool the model runs on could not be started.
    #[error("the embedding model's threads could not be started")]
    Threads(#[source] rayon::ThreadPoolBuildError),
    /// The list of the digests the files must have, built into the server, is not valid.
    #[error("the embedding model's list of expected digests is not valid")]
    Digests(#[source] DigestError),
    /// The model's name and version do not name a model.
    #[error("the embedding model's name and version are not valid")]
    Model(#[source] ModelIdError),
}

/// What is wrong with the list of the digests the model's files must have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum DigestError {
    /// A line is not a SHA-256 in lowercase hexadecimal followed by a file name.
    #[error("line {line} is not a SHA-256 followed by a file name")]
    Malformed {
        /// The line, counted from 1.
        line: usize,
    },
    /// No line names one of the model's files.
    #[error("no line names {0}")]
    Missing(&'static str),
}

/// What is wrong with one of the model's files.
#[derive(Debug, Error)]
pub enum FileFault {
    /// It is not in the directory.
    #[error("{0} is missing")]
    Missing(&'static str),
    /// It is there and could not be read.
    #[error("{file} cannot be read ({source})")]
    Unreadable {
        /// The file.
        file: &'static str,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// It holds other bytes than the file the model was built for: its SHA-256 differs.
    #[error("{0} is not the expected file, its SHA-256 differs")]
    Mismatch(&'static str),
}

fn describe(faults: &[FileFault]) -> String {
    faults
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Why the model could not embed a batch of texts.
#[derive(Debug, Error)]
pub(crate) enum RunError {
    /// The texts could not be split into the model's tokens.
    #[error("the texts could not be tokenized")]
    Tokenize(#[source] Box<dyn Error + Send + Sync>),
    /// The model's computation failed.
    #[error("the model's computation failed")]
    Model(#[source] candle_core::Error),
    /// The model answered numbers that are not a vector.
    #[error("the model answered numbers that are not a vector")]
    Vector(#[source] VectorError),
    /// The thread the batch ran on ended abnormally.
    #[error("the embedding thread ended abnormally")]
    Thread(#[source] tokio::task::JoinError),
}

impl From<candle_core::Error> for RunError {
    fn from(error: candle_core::Error) -> Self {
        Self::Model(error)
    }
}
