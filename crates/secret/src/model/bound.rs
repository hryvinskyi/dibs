//! What a request turns out to run: the real files behind its words, with what they hold.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::digest::Digest;
use super::key::OperationKey;
use super::names::Mappings;
use super::path::AbsolutePath;
use super::request::UseRequest;
use super::shown_text::ShownText;

/// How many of a use's arguments are fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fixed {
    /// Every one, and none may follow.
    All,
    /// This many from the first on. Any others may follow, or none.
    First(NonZeroUsize),
}

/// How a use is looked at: which arguments count, and which files are bound beside them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    /// The arguments that count.
    pub fixed: Fixed,
    /// The bound files. In a rule's shape these are their real paths.
    pub bound: BTreeSet<AbsolutePath>,
}

/// Why a use does not have a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ShapeError {
    /// More arguments were to be fixed than there are.
    #[error("{asked} arguments cannot be fixed where {fixed} can")]
    TooFewArguments {
        /// How many were to be fixed.
        asked: usize,
        /// How many there are to fix.
        fixed: usize,
    },
    /// What was found belongs to other arguments than the request's.
    #[error("the arguments that were bound are not the ones that were asked for")]
    OtherArguments,
}

/// A file as it was read: where it really is, and the digest of what it holds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BoundFile {
    /// Its path with every link followed.
    pub real_path: AbsolutePath,
    /// The digest of its content.
    pub digest: Digest,
}

/// The program that reads a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interpreter {
    /// Its file.
    pub file: BoundFile,
    /// The one argument the script's first line gives it.
    pub argument: Option<String>,
}

/// What is known of a program that is a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// The program that reads it.
    pub interpreter: Interpreter,
    /// Its text, from the same read as its digest.
    pub text: ShownText,
}

/// A fixed argument: the text as given, and the file it names when it names one.
///
/// The text counts even then. A link named like an option can lead to an approved file, and the
/// program gets the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    text: String,
    file: Option<(BoundFile, ShownText)>,
}

impl Argument {
    /// An argument that names no file.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            file: None,
        }
    }

    /// An argument that names `file`, whose content `shown` came from the same read as its digest.
    pub fn naming(text: impl Into<String>, file: BoundFile, shown: ShownText) -> Self {
        Self {
            text: text.into(),
            file: Some((file, shown)),
        }
    }

    /// The text as given.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The file it names.
    pub fn file(&self) -> Option<&BoundFile> {
        self.file.as_ref().map(|(file, _)| file)
    }

    /// The text of the file it names, for the person to read.
    pub fn shown(&self) -> Option<&ShownText> {
        self.file.as_ref().map(|(_, shown)| shown)
    }
}

/// What a binder found for a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The program's file.
    pub program: BoundFile,
    /// What else is known of the program when it is a script.
    pub script: Option<Script>,
    /// The fixed arguments, in their order.
    pub arguments: Vec<Argument>,
    /// The real path of the folder.
    pub folder: AbsolutePath,
    /// The files bound beside them.
    pub bound: Vec<BoundFile>,
}

/// A use as it would run: what a person approves, what a rule is made of and what is started.
///
/// The program is here by its real path alone. The word the request gave for it is neither kept nor
/// part of the key: a program that acts by the name it was started under would do another thing under
/// another link to it. So a launcher starts it under its real path, and gives that as its name too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundUse {
    program: BoundFile,
    script: Option<Script>,
    fixed: Fixed,
    arguments: Vec<Argument>,
    free: Vec<String>,
    folder: AbsolutePath,
    mappings: Mappings,
    bound: BTreeSet<BoundFile>,
}

impl BoundUse {
    /// The use `request` asks for, with `fixed` of its arguments fixed, given what was found for
    /// exactly those. The other arguments are kept as text alone.
    ///
    /// # Errors
    /// [`ShapeError::TooFewArguments`] when the request has fewer arguments than are to be fixed, and
    /// [`ShapeError::OtherArguments`] when what was found is not for the fixed ones.
    pub fn new(request: &UseRequest, fixed: Fixed, found: Found) -> Result<Self, ShapeError> {
        let (counted, free) = fixed.divide(request.arguments())?;
        if !found.arguments.iter().map(Argument::text).eq(counted) {
            return Err(ShapeError::OtherArguments);
        }
        Ok(Self {
            program: found.program,
            script: found.script,
            fixed,
            arguments: found.arguments,
            free: free.to_vec(),
            folder: found.folder,
            mappings: request.mappings().clone(),
            bound: found.bound.into_iter().collect(),
        })
    }

    /// The same use with only the first `count` arguments fixed. No file is read again: what the
    /// person approves is what they saw.
    ///
    /// # Errors
    /// [`ShapeError::TooFewArguments`] when fewer are fixed already.
    pub fn keeping_first(&self, count: NonZeroUsize) -> Result<Self, ShapeError> {
        let fixed = Fixed::First(count);
        let (kept, freed) = fixed.divide(&self.arguments)?;
        Ok(Self {
            fixed,
            arguments: kept.to_vec(),
            free: freed
                .iter()
                .map(|argument| argument.text.clone())
                .chain(self.free.iter().cloned())
                .collect(),
            ..self.clone()
        })
    }

    /// The program's file.
    pub fn program(&self) -> &BoundFile {
        &self.program
    }

    /// The interpreter and the text, when the program is a script.
    pub fn script(&self) -> Option<&Script> {
        self.script.as_ref()
    }

    /// How many arguments are fixed.
    pub fn fixed(&self) -> Fixed {
        self.fixed
    }

    /// The fixed arguments, in their order.
    pub fn fixed_arguments(&self) -> &[Argument] {
        &self.arguments
    }

    /// The arguments after the fixed ones, as text. Nothing was looked up for them.
    pub fn free_arguments(&self) -> &[String] {
        &self.free
    }

    /// The real path of the folder it runs in.
    pub fn folder(&self) -> &AbsolutePath {
        &self.folder
    }

    /// Which variable carries which secret.
    pub fn mappings(&self) -> &Mappings {
        &self.mappings
    }

    /// The files bound beside the program and its arguments.
    pub fn bound(&self) -> &BTreeSet<BoundFile> {
        &self.bound
    }

    /// Every file it depends on: the program, the interpreter, the files of the fixed arguments and
    /// the bound ones. All of them are to hold the same still when it starts.
    pub fn files(&self) -> impl Iterator<Item = &BoundFile> {
        std::iter::once(&self.program)
            .chain(self.script.iter().map(|script| &script.interpreter.file))
            .chain(self.arguments.iter().filter_map(Argument::file))
            .chain(&self.bound)
    }

    /// Its shape, the bound files by their real paths.
    pub fn shape(&self) -> Shape {
        Shape {
            fixed: self.fixed,
            bound: self
                .bound
                .iter()
                .map(|file| file.real_path.clone())
                .collect(),
        }
    }

    /// Its key.
    pub fn key(&self) -> OperationKey {
        OperationKey::of(self)
    }
}

impl Fixed {
    /// Divides arguments into the fixed ones and the free ones after them.
    ///
    /// # Errors
    /// [`ShapeError::TooFewArguments`] when there are fewer than are to be fixed.
    pub fn divide<T>(self, arguments: &[T]) -> Result<(&[T], &[T]), ShapeError> {
        match self {
            Self::All => Ok((arguments, &[])),
            Self::First(count) => {
                arguments
                    .split_at_checked(count.get())
                    .ok_or(ShapeError::TooFewArguments {
                        asked: count.get(),
                        fixed: arguments.len(),
                    })
            }
        }
    }
}

#[cfg(test)]
mod tests;
