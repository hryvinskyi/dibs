//! What an agent asks for. Everything here is the asker's word: it names what to run and can only
//! tighten what is approved.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::bound::{Fixed, Shape};
use super::names::Mappings;
use super::path::AbsolutePath;
use super::process::ProcessId;
use crate::text::string_value;

/// The parts of a [`UseRequest`], not checked yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UseRequestParts {
    /// The program, by path or by name.
    pub program: String,
    /// Its arguments, without the program.
    pub arguments: Vec<String>,
    /// The folder it runs in.
    pub folder: AbsolutePath,
    /// Which variable carries which secret.
    pub mappings: Mappings,
    /// The files to bind beside the program and its arguments.
    pub bind: Vec<AbsolutePath>,
    /// The process a rule for this task would be tied to.
    pub asker: Option<ProcessId>,
}

/// One use of secrets an agent asks for: a program, its arguments as given, the folder, the secrets,
/// and the files to bind.
///
/// It holds at most [`MAX_ARGUMENTS`](Self::MAX_ARGUMENTS) arguments and
/// [`MAX_ARGUMENT_BYTES`](Self::MAX_ARGUMENT_BYTES) of them in all, so that the window can show every
/// one. More is refused, never cut. It has no field for free arguments, returned output or delivery
/// through the environment: those only the person chooses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "UseRequestParts", into = "UseRequestParts")]
pub struct UseRequest(UseRequestParts);

/// Why a request is not taken. It never repeats what was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RequestError {
    /// The program's word is empty or longer than any path.
    #[error("a program is named in 1 to {max} bytes", max = AbsolutePath::MAX_BYTES)]
    Program,
    /// There are too many arguments to show.
    #[error("a program is given at most {max} arguments", max = UseRequest::MAX_ARGUMENTS)]
    TooManyArguments,
    /// The arguments are too long to show.
    #[error("the arguments have at most {max} bytes in all", max = UseRequest::MAX_ARGUMENT_BYTES)]
    ArgumentsTooLong,
    /// There are too many files to bind.
    #[error("at most {max} files are bound", max = UseRequest::MAX_FILES)]
    TooManyFiles,
    /// The program or an argument holds a NUL, which ends it for the system.
    #[error("neither the program nor an argument holds a NUL")]
    Nul,
}

impl UseRequest {
    /// The most arguments.
    pub const MAX_ARGUMENTS: usize = 256;

    /// The most bytes of all arguments together.
    pub const MAX_ARGUMENT_BYTES: usize = 32 * 1024;

    /// The most files to bind.
    pub const MAX_FILES: usize = 32;

    /// Takes a request that holds no more than a person can be shown.
    ///
    /// # Errors
    /// [`RequestError`] when the parts break the rules above.
    pub fn new(parts: UseRequestParts) -> Result<Self, RequestError> {
        let texts = || std::iter::once(&parts.program).chain(&parts.arguments);
        if !(1..=AbsolutePath::MAX_BYTES).contains(&parts.program.len()) {
            Err(RequestError::Program)
        } else if parts.arguments.len() > Self::MAX_ARGUMENTS {
            Err(RequestError::TooManyArguments)
        } else if parts.arguments.iter().map(String::len).sum::<usize>() > Self::MAX_ARGUMENT_BYTES
        {
            Err(RequestError::ArgumentsTooLong)
        } else if parts.bind.len() > Self::MAX_FILES {
            Err(RequestError::TooManyFiles)
        } else if texts().any(|text| text.contains('\0')) {
            Err(RequestError::Nul)
        } else {
            Ok(Self(parts))
        }
    }

    /// The program as it was asked for: a path, relative to the folder unless it starts with `/`, when
    /// it holds a `/`, and otherwise a name to look up.
    pub fn program(&self) -> &str {
        &self.0.program
    }

    /// The arguments as given.
    pub fn arguments(&self) -> &[String] {
        &self.0.arguments
    }

    /// The folder to run in.
    pub fn folder(&self) -> &AbsolutePath {
        &self.0.folder
    }

    /// Which variable carries which secret.
    pub fn mappings(&self) -> &Mappings {
        &self.0.mappings
    }

    /// The files it asks to bind.
    ///
    /// Rules keep the real paths of their bound files, and a rule that does not hold a path named here
    /// is not tried. So whoever makes the request resolves them first; a path that still goes through
    /// a link asks the person once more than needed, and never lets a rule cover more.
    pub fn bind(&self) -> &[AbsolutePath] {
        &self.0.bind
    }

    /// The process it names as the one that asks. It counts only once it was checked to be an ancestor
    /// of the process that sent the request.
    pub fn asker(&self) -> Option<ProcessId> {
        self.0.asker
    }

    /// The shape to bind it under when no rule covers it and the person is asked: every argument fixed,
    /// with the files it names.
    pub fn exact_shape(&self) -> Shape {
        Shape {
            fixed: Fixed::All,
            bound: self.0.bind.iter().cloned().collect::<BTreeSet<_>>(),
        }
    }
}

impl TryFrom<UseRequestParts> for UseRequest {
    type Error = RequestError;

    fn try_from(parts: UseRequestParts) -> Result<Self, Self::Error> {
        Self::new(parts)
    }
}

impl From<UseRequest> for UseRequestParts {
    fn from(request: UseRequest) -> Self {
        request.0
    }
}

/// A use that is to run, with what is said about it. Whether a use *would* run is asked with the
/// [`UseRequest`] alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunRequest {
    /// What is to run.
    #[serde(rename = "use")]
    pub request: UseRequest,
    /// Why, in the asker's words.
    pub reason: Reason,
    /// The work item it is for.
    pub item: Option<ItemLabel>,
}

/// Why an agent asks, in its own words: 1 to [`MAX_CHARS`](Self::MAX_CHARS) characters, not all of
/// them blank. Nothing in it is checked, so the person is shown it as the asker's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Reason(String);

/// Why a text is not a reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ReasonError {
    /// The text breaks the rules above.
    #[error("a reason is 1 to {max} characters that are not all blank", max = Reason::MAX_CHARS)]
    Malformed,
}

impl Reason {
    /// The longest reason, in characters.
    pub const MAX_CHARS: usize = 500;

    /// Takes a reason exactly as given.
    ///
    /// # Errors
    /// [`ReasonError::Malformed`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, ReasonError> {
        if value.chars().count() <= Self::MAX_CHARS && !value.trim().is_empty() {
            Ok(Self(value.to_owned()))
        } else {
            Err(ReasonError::Malformed)
        }
    }
}

string_value!(Reason, ReasonError);

/// The label of the work item a run is for, as the asker gives it: 1 to
/// [`MAX_CHARS`](Self::MAX_CHARS) characters and no control characters. Nothing checks that the item
/// exists.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ItemLabel(String);

/// Why a text is not a work item's label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ItemLabelError {
    /// The text breaks the rules above.
    #[error("a work item is named in 1 to {max} characters on one line", max = ItemLabel::MAX_CHARS)]
    Malformed,
}

impl ItemLabel {
    /// The longest label, in characters.
    pub const MAX_CHARS: usize = 200;

    /// Takes a label exactly as given.
    ///
    /// # Errors
    /// [`ItemLabelError::Malformed`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, ItemLabelError> {
        let ok = (1..=Self::MAX_CHARS).contains(&value.chars().count())
            && !value.chars().any(char::is_control);
        if ok {
            Ok(Self(value.to_owned()))
        } else {
            Err(ItemLabelError::Malformed)
        }
    }
}

string_value!(ItemLabel, ItemLabelError);

#[cfg(test)]
mod tests;
