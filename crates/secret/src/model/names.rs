//! The names of secrets and of the variables a program finds them under.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::string_value;

/// The name of a secret: 1 to 64 characters, lowercase ASCII letters, digits, `-`, `_` and `.`, the
/// first a letter or a digit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SecretName(String);

/// Why a text is not a secret's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SecretNameError {
    /// The text breaks the rules above.
    #[error(
        "a secret is named in 1 to 64 lowercase letters, digits, '-', '_' or '.', starting with a \
         letter or a digit"
    )]
    Malformed,
}

impl SecretName {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 64;

    /// Takes a name exactly as given.
    ///
    /// # Errors
    /// [`SecretNameError::Malformed`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, SecretNameError> {
        let plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        let ok = value.len() <= Self::MAX_CHARS
            && value.bytes().next().is_some_and(plain)
            && value
                .bytes()
                .all(|byte| plain(byte) || matches!(byte, b'-' | b'_' | b'.'));
        if ok {
            Ok(Self(value.to_owned()))
        } else {
            Err(SecretNameError::Malformed)
        }
    }
}

string_value!(SecretName, SecretNameError);

/// The name a program finds a secret under: a C identifier of at most 64 characters that is not
/// reserved.
///
/// Reserved are the names of the fixed environment a program is started with, the names that change
/// how a program is loaded or started, and every name that starts with `YW_`, which tells the program
/// where its values are.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VariableName(String);

/// Why a text is not a variable a secret can be mapped to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum VariableNameError {
    /// The text is no C identifier of at most 64 characters.
    #[error(
        "a variable is named in 1 to 64 ASCII letters, digits or '_', not starting with a digit"
    )]
    Malformed,
    /// The name steers the program instead of carrying a value to it.
    #[error("this variable is set by yw or changes how a program starts, so it carries no secret")]
    Reserved,
}

/// The reserved names that stand alone.
const RESERVED: [&str; 23] = [
    // The fixed environment.
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "PATH",
    "LANG",
    "TMPDIR",
    // Read by a shell or an interpreter as it starts.
    "BASH_ENV",
    "BASHOPTS",
    "ENV",
    "IFS",
    "NODE_OPTIONS",
    "NODE_PATH",
    "PERLLIB",
    "PHP_INI_SCAN_DIR",
    "PHPRC",
    "RUBYLIB",
    "RUBYOPT",
    "SHELLOPTS",
    "ZDOTDIR",
    // Read by the programs of macOS that look up the real one and start it.
    "DEVELOPER_DIR",
    "SDKROOT",
    "TOOLCHAINS",
];

/// What the reserved families of names start with.
const RESERVED_PREFIXES: [&str; 8] = [
    "DYLD_", "LD_", "PERL5", "PYTHON", "GIT_", "SSH_", "YW_", "xcrun_",
];

impl VariableName {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 64;

    /// Takes a name exactly as given.
    ///
    /// # Errors
    /// [`VariableNameError`] when the text breaks the rules above.
    pub fn parse(value: &str) -> Result<Self, VariableNameError> {
        let identifier = (1..=Self::MAX_CHARS).contains(&value.len())
            && !value.starts_with(|first: char| first.is_ascii_digit())
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        if !identifier {
            Err(VariableNameError::Malformed)
        } else if RESERVED.contains(&value)
            || RESERVED_PREFIXES
                .iter()
                .any(|prefix| value.starts_with(prefix))
        {
            Err(VariableNameError::Reserved)
        } else {
            Ok(Self(value.to_owned()))
        }
    }
}

string_value!(VariableName, VariableNameError);

/// A variable and the secret whose value it carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    /// The variable the program looks under.
    pub variable: VariableName,
    /// The secret it finds there.
    pub secret: SecretName,
}

/// Which variable carries which secret: 1 to [`MAX`](Self::MAX) variables, each once, in the order of
/// their names whatever order they were given in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Mapping>", into = "Vec<Mapping>")]
pub struct Mappings(BTreeMap<VariableName, SecretName>);

/// Why mappings are not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum MappingsError {
    /// There is none, or there are too many.
    #[error("a run is given 1 to {max} secrets", max = Mappings::MAX)]
    Count,
    /// One variable is given twice. Neither secret is picked over the other.
    #[error("a variable is mapped to one secret, not to two")]
    Duplicate,
}

impl Mappings {
    /// The most variables of one run.
    pub const MAX: usize = 16;

    /// Takes mappings in any order.
    ///
    /// # Errors
    /// [`MappingsError`] when they break the rules above.
    pub fn new(given: impl IntoIterator<Item = Mapping>) -> Result<Self, MappingsError> {
        let mut mappings = BTreeMap::new();
        for Mapping { variable, secret } in given {
            if mappings.insert(variable, secret).is_some() {
                return Err(MappingsError::Duplicate);
            }
        }
        if (1..=Self::MAX).contains(&mappings.len()) {
            Ok(Self(mappings))
        } else {
            Err(MappingsError::Count)
        }
    }

    /// Each variable with its secret, in the order of the variables' names.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&VariableName, &SecretName)> {
        self.0.iter()
    }

    /// Whether some variable carries `secret`.
    pub fn name(&self, secret: &SecretName) -> bool {
        self.0.values().any(|named| named == secret)
    }
}

impl TryFrom<Vec<Mapping>> for Mappings {
    type Error = MappingsError;

    fn try_from(given: Vec<Mapping>) -> Result<Self, Self::Error> {
        Self::new(given)
    }
}

impl From<Mappings> for Vec<Mapping> {
    fn from(mappings: Mappings) -> Self {
        mappings
            .0
            .into_iter()
            .map(|(variable, secret)| Mapping { variable, secret })
            .collect()
    }
}

#[cfg(test)]
mod tests;
