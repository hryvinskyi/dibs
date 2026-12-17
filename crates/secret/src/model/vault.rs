//! The one document the vault keeps, and how it is written.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;
use zeroize::Zeroizing;

use super::bound::{Fixed, Shape};
use super::digest::{Digest, hex_value};
use super::encoding::{Length, Sink, Source};
use super::key::OperationKey;
use super::names::{Mapping, Mappings, SecretName, VariableName};
use super::path::AbsolutePath;
use super::permissions::{Delivery, Output, Permissions};
use super::rule::{Authority, Description, Rule};
use super::run::{RunValue, RunValues};
use super::value::{JournalKey, OutputKey, SecretValue};

/// What every document starts with.
const MAGIC: &[u8; 16] = b"yw-secret vault\0";

/// The version of the encoding this build writes, and the only one it reads.
const VERSION: u32 = 1;

/// The id of a vault, shown in 32 lowercase hexadecimal digits. A vault made anew gets another one, so
/// a journal says which vault it belongs to.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VaultId([u8; 16]);

hex_value!(VaultId, 16);

/// Everything the vault keeps, as one document: the values, the rules, the journal's key, the key of
/// private output, and the vault's id. Kept apart, another program of the same user could plant one of
/// them beside the real others.
///
/// A value is set only by [`with_secret`](Self::with_secret), which ends every rule that names the
/// secret. So no rule is older than a value it covers, not even one that a planted document brought
/// along for a secret it did not hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultDocument {
    id: VaultId,
    journal_key: JournalKey,
    output_key: OutputKey,
    values: BTreeMap<SecretName, SecretValue>,
    rules: Authority,
}

/// Why bytes are no document this build reads. Neither is an empty vault: to take it for one would
/// throw the values away at the next change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum VaultFormatError {
    /// The document says it is of a version this build does not know.
    #[error("the vault was written by another version of yw (format {version})")]
    UnknownVersion {
        /// That version.
        version: u32,
    },
    /// The bytes are not what any build wrote.
    #[error("the vault's content is damaged")]
    Damaged,
}

/// The vault holds no secret of this name.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("there is no secret named {0}")]
pub struct UnknownSecret(pub SecretName);

impl VaultDocument {
    /// A vault with no secrets and no rules.
    pub fn new(id: VaultId, journal_key: JournalKey, output_key: OutputKey) -> Self {
        Self {
            id,
            journal_key,
            output_key,
            values: BTreeMap::new(),
            rules: Authority::default(),
        }
    }

    /// This vault with `value` as the secret `name`, new or in place of the one it had. Every rule that
    /// names the secret ends, and `output_key`, a fresh one, takes the place of the key that private
    /// output was sealed under.
    #[must_use]
    pub fn with_secret(
        mut self,
        name: SecretName,
        value: SecretValue,
        output_key: OutputKey,
    ) -> Self {
        self.rules = self.rules.without_secret(&name);
        self.values.insert(name, value);
        self.output_key = output_key;
        self
    }

    /// This vault with `rule`, in place of the one under its key.
    #[must_use]
    pub fn with_rule(mut self, rule: Rule) -> Self {
        self.rules = self.rules.with(rule);
        self
    }

    /// This vault without the rule under `key`.
    #[must_use]
    pub fn without_rule(mut self, key: OperationKey) -> Self {
        self.rules = self.rules.without(key);
        self
    }

    /// Its id.
    pub fn id(&self) -> VaultId {
        self.id
    }

    /// The key of its journal.
    pub fn journal_key(&self) -> &JournalKey {
        &self.journal_key
    }

    /// The key private output is sealed under now.
    pub fn output_key(&self) -> &OutputKey {
        &self.output_key
    }

    /// The rules it holds.
    pub fn rules(&self) -> &Authority {
        &self.rules
    }

    /// The names of its secrets, in order.
    pub fn names(&self) -> impl ExactSizeIterator<Item = &SecretName> {
        self.values.keys()
    }

    /// The value of a secret.
    pub fn value(&self, name: &SecretName) -> Option<&SecretValue> {
        self.values.get(name)
    }

    /// The values a run with these mappings is given.
    ///
    /// # Errors
    /// [`UnknownSecret`] with the first one it does not hold.
    pub fn values_for(&self, mappings: &Mappings) -> Result<RunValues, UnknownSecret> {
        mappings
            .iter()
            .map(|(variable, secret)| {
                let value = self
                    .value(secret)
                    .ok_or_else(|| UnknownSecret(secret.clone()))?;
                Ok(RunValue {
                    variable: variable.clone(),
                    secret: secret.clone(),
                    value: value.clone(),
                })
            })
            .collect::<Result<_, _>>()
            .map(RunValues::new)
    }

    /// The document as the vault stores it. The buffer is wiped when it is dropped.
    ///
    /// Numbers are 8 bytes, highest first; a field or a list comes after the number of its bytes or
    /// items; a byte is 0 or 1 before what may be missing and for each choice of two. In this order:
    ///
    /// 1. the 16 bytes `yw-secret vault` and NUL, then the version, 4 bytes, highest first;
    /// 2. the fields of the vault's id, the journal's key and the output key;
    /// 3. the list of the secrets in the order of their names, each with the fields of name and value;
    /// 4. the list of the rules in the order of their keys, each with the field of its key; the option
    ///    of how many leading arguments it fixes, none when it fixes all; the list of the bound paths;
    ///    the bytes of the delivery (1 through the environment) and the output (1 returned); then the
    ///    program, the list of the fixed arguments, the folder, the list of the variables, each with
    ///    its secret, and the time it was saved in nanoseconds since 1970, 16 bytes, highest first;
    /// 5. the SHA-256 of all that, 32 bytes. It shows damage; it does not show who wrote the document.
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        let mut length = Length::default();
        self.write(&mut length);
        let mut bytes = Zeroizing::new(Vec::with_capacity(length.0 + size_of::<Digest>()));
        self.write(&mut *bytes);
        let check = Digest::of(&bytes);
        bytes.extend_from_slice(check.as_bytes());
        bytes
    }

    /// Reads a document back. Wiping `bytes` is the caller's.
    ///
    /// # Errors
    /// [`VaultFormatError::UnknownVersion`] for a document of another version, and
    /// [`VaultFormatError::Damaged`] for anything but exactly the bytes [`encode`](Self::encode) gives.
    pub fn decode(bytes: &[u8]) -> Result<Self, VaultFormatError> {
        let damaged = VaultFormatError::Damaged;
        let mut source = Source::new(bytes);
        if source.array().as_ref() != Some(MAGIC) {
            return Err(damaged);
        }
        let version = u32::from_be_bytes(source.array().ok_or(damaged)?);
        if version != VERSION {
            return Err(VaultFormatError::UnknownVersion { version });
        }
        let document = Self::read(&mut source).ok_or(damaged)?;
        // Written again it must be the same bytes. That checks the digest at the end, and it refuses
        // what reads well and no build writes: a name given twice, another order, bytes left over.
        if document.encode().as_slice() == bytes {
            Ok(document)
        } else {
            Err(damaged)
        }
    }

    fn write(&self, sink: &mut impl Sink) {
        sink.put(MAGIC);
        sink.put(&VERSION.to_be_bytes());
        sink.field(self.id.as_bytes());
        sink.field(self.journal_key.expose());
        sink.field(self.output_key.expose());
        sink.list(self.values.iter(), |sink, (name, value)| {
            sink.field(name.as_str().as_bytes());
            sink.field(value.expose().as_bytes());
        });
        sink.list(self.rules.iter(), write_rule);
    }

    /// Reads what follows the version, up to the digest.
    fn read(source: &mut Source<'_>) -> Option<Self> {
        Some(Self {
            id: VaultId::from_bytes(source.fixed()?),
            journal_key: JournalKey::from_bytes(source.fixed()?),
            output_key: OutputKey::from_bytes(source.fixed()?),
            values: source
                .list(|source| {
                    let name = SecretName::parse(source.text()?).ok()?;
                    Some((name, SecretValue::parse(source.text()?).ok()?))
                })?
                .into_iter()
                .collect(),
            rules: source
                .list(read_rule)?
                .into_iter()
                .fold(Authority::default(), Authority::with),
        })
    }
}

fn write_rule<S: Sink>(sink: &mut S, rule: &Rule) {
    let shape = rule.shape();
    let first = match shape.fixed {
        Fixed::All => None,
        Fixed::First(count) => Some(count.get()),
    };
    let permissions = rule.permissions();
    let description = rule.description();
    sink.field(rule.key().as_bytes());
    sink.option(first, S::count);
    sink.list(shape.bound.iter(), |sink, path| {
        sink.field(path.as_str().as_bytes());
    });
    sink.put(&[
        u8::from(permissions.delivery == Delivery::Environment),
        u8::from(permissions.output == Output::Returned),
    ]);
    sink.field(description.program.as_str().as_bytes());
    sink.list(description.arguments.iter(), |sink, argument| {
        sink.field(argument.as_bytes());
    });
    sink.field(description.folder.as_str().as_bytes());
    sink.list(description.mappings.iter(), |sink, (variable, secret)| {
        sink.field(variable.as_str().as_bytes());
        sink.field(secret.as_str().as_bytes());
    });
    sink.put(&rule.saved_at().unix_timestamp_nanos().to_be_bytes());
}

fn read_rule(source: &mut Source<'_>) -> Option<Rule> {
    let path = |source: &mut Source<'_>| AbsolutePath::parse(source.text()?).ok();
    let key = OperationKey::from_bytes(source.fixed()?);
    let shape = Shape {
        fixed: match source.option(Source::count)? {
            None => Fixed::All,
            Some(count) => Fixed::First(NonZeroUsize::new(count)?),
        },
        bound: source.list(path)?.into_iter().collect(),
    };
    let permissions = Permissions {
        delivery: if source.flag()? {
            Delivery::Environment
        } else {
            Delivery::Descriptor
        },
        output: if source.flag()? {
            Output::Returned
        } else {
            Output::Private
        },
    };
    let description = Description {
        program: path(source)?,
        arguments: source.list(|source| source.text().map(str::to_owned))?,
        folder: path(source)?,
        mappings: Mappings::new(source.list(|source| {
            Some(Mapping {
                variable: VariableName::parse(source.text()?).ok()?,
                secret: SecretName::parse(source.text()?).ok()?,
            })
        })?)
        .ok()?,
    };
    let saved_at =
        OffsetDateTime::from_unix_timestamp_nanos(i128::from_be_bytes(source.array()?)).ok()?;
    Rule::restore(key, shape, permissions, description, saved_at)
}

#[cfg(test)]
mod tests;
