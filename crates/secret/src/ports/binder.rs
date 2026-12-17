//! Finding the files behind a request.

use thiserror::Error;

use crate::model::{AbsolutePath, BoundUse, Shape, ShapeError, UseRequest};

/// Why a file cannot be used for what it was named for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum FileProblem {
    /// There is none.
    #[error("it does not exist")]
    Missing,
    /// It is a folder where a file is needed, the other way round, or neither.
    #[error("it is of the wrong kind")]
    WrongKind,
    /// It is to be run and is not executable.
    #[error("it is not executable")]
    NotExecutable,
    /// The system does not let it be read.
    #[error("it cannot be read")]
    Unreadable,
    /// It is larger than what is read, or than what the other files of the request left of that.
    #[error("it is larger than what is read for one request")]
    TooLarge,
    /// Its real path cannot be shown as it is, or is too long.
    #[error("its real path is not UTF-8 text of a usable length")]
    Path,
}

/// Why a script has no interpreter to start.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InterpreterProblem {
    /// The first line is neither `#!` with an absolute path and at most one argument, nor
    /// `#!/usr/bin/env` with one name.
    #[error("its first line names no interpreter in a form yw starts")]
    Line,
    /// The interpreter itself cannot be used.
    #[error("its interpreter {interpreter} cannot be used: {why}")]
    File {
        /// The path or the name the script gives.
        interpreter: String,
        /// What is wrong with it.
        why: FileProblem,
    },
    /// The interpreter is a script too.
    #[error("its interpreter {interpreter} is itself a script")]
    Script {
        /// The path or the name the script gives.
        interpreter: String,
    },
    /// How this interpreter takes a script that has no name any more is not known. It is not started
    /// with the script's path instead, which another program could write to while it runs.
    #[error("yw does not know how to give a script to {interpreter} safely")]
    Unknown {
        /// The interpreter's name.
        interpreter: String,
    },
}

/// Why a request has no operation under a shape. The sentences name what was asked for, so they are
/// for the asker and the person, not for a log.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BindProblem {
    /// The program cannot be used.
    #[error("the program {program} cannot be used: {why}")]
    Program {
        /// The program as it was asked for.
        program: String,
        /// What is wrong with it.
        why: FileProblem,
    },
    /// The program is a script that cannot be started.
    #[error("the script {program} cannot be started: {why}")]
    Interpreter {
        /// The program as it was asked for.
        program: String,
        /// What is wrong with its interpreter.
        why: InterpreterProblem,
    },
    /// The folder cannot be used.
    #[error("the folder {folder} cannot be used: {why}")]
    Folder {
        /// The folder as it was asked for.
        folder: AbsolutePath,
        /// What is wrong with it.
        why: FileProblem,
    },
    /// A file a fixed argument names, or one to bind, cannot be used.
    #[error("the file {file} cannot be used: {why}")]
    File {
        /// The file as it was named.
        file: String,
        /// What is wrong with it.
        why: FileProblem,
    },
    /// The request does not have the shape.
    #[error(transparent)]
    Shape(#[from] ShapeError),
}

/// Resolves the program, the interpreter, the folder and the files of a request, and reads them.
pub trait Binder: Send + Sync {
    /// The use `request` comes to under `shape`. Read are the program, its interpreter, the files the
    /// fixed arguments name and every file of `shape.bound`, whether the request names it or not.
    /// Nothing is looked up for the arguments `shape` leaves free.
    ///
    /// The [`ShownText`](crate::model::ShownText) of a script and of an argument's file comes from the
    /// same read as its digest, so that what the person reads is what the key stands for; at most
    /// [`ShownText::MAX_BYTES`](crate::model::ShownText::MAX_BYTES) are kept for all of them together.
    ///
    /// # Errors
    /// [`BindProblem`]. A file that is missing is never left out of the use.
    fn bind(&self, request: &UseRequest, shape: &Shape) -> Result<BoundUse, BindProblem>;
}
