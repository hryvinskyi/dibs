//! The rules a person approved, and which of them a request is tried under.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use time::{OffsetDateTime, UtcOffset};

use super::bound::{Argument, BoundUse, Fixed, Shape};
use super::key::OperationKey;
use super::names::{Mappings, SecretName};
use super::path::AbsolutePath;
use super::permissions::Permissions;
use super::request::UseRequest;

/// What a person is shown of a rule beside its shape and its permissions. None of it decides what the
/// rule covers, except that a request with other mappings is not tried under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    /// The real path of the program.
    pub program: AbsolutePath,
    /// The fixed arguments as they were given.
    pub arguments: Vec<String>,
    /// The real path of the folder.
    pub folder: AbsolutePath,
    /// Which variable carries which secret.
    pub mappings: Mappings,
}

/// An approval that stays: every use with this key runs unasked, as far as the permissions go.
///
/// A rule is made of the use the person saw, so its key, its shape and its description always belong
/// together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    key: OperationKey,
    shape: Shape,
    permissions: Permissions,
    description: Description,
    saved_at: OffsetDateTime,
}

impl Rule {
    /// The rule that covers `bound` and what has the same key.
    pub fn of(bound: &BoundUse, permissions: Permissions, saved_at: OffsetDateTime) -> Self {
        Self {
            key: bound.key(),
            shape: bound.shape(),
            permissions,
            description: Description {
                program: bound.program().real_path.clone(),
                arguments: bound
                    .fixed_arguments()
                    .iter()
                    .map(Argument::text)
                    .map(str::to_owned)
                    .collect(),
                folder: bound.folder().clone(),
                mappings: bound.mappings().clone(),
            },
            saved_at: saved_at.to_offset(UtcOffset::UTC),
        }
    }

    /// The rule a document holds, unless its parts contradict each other: a shape that fixes another
    /// number of arguments than the description names.
    pub(super) fn restore(
        key: OperationKey,
        shape: Shape,
        permissions: Permissions,
        description: Description,
        saved_at: OffsetDateTime,
    ) -> Option<Self> {
        let agrees = match shape.fixed {
            Fixed::All => true,
            Fixed::First(count) => count.get() == description.arguments.len(),
        };
        agrees.then_some(Self {
            key,
            shape,
            permissions,
            description,
            saved_at,
        })
    }

    /// The key of what it covers.
    pub fn key(&self) -> OperationKey {
        self.key
    }

    /// The shape a request is bound under to compare its key.
    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// What it permits.
    pub fn permissions(&self) -> Permissions {
        self.permissions
    }

    /// What a person is shown of it.
    pub fn description(&self) -> &Description {
        &self.description
    }

    /// When it was approved, in UTC.
    pub fn saved_at(&self) -> OffsetDateTime {
        self.saved_at
    }

    /// Whether it covers `bound`. Only the key decides.
    pub fn covers(&self, bound: &BoundUse) -> bool {
        self.key == bound.key()
    }

    /// Whether `request`, as far as it can be told without reading a file, could turn out to be
    /// covered.
    fn could_cover(&self, request: &UseRequest) -> bool {
        let given = request.arguments().len();
        let fixed = self.description.arguments.len();
        let enough = match self.shape.fixed {
            Fixed::All => given == fixed,
            Fixed::First(_) => given >= fixed,
        };
        enough
            && self.description.mappings == *request.mappings()
            && request
                .bind()
                .iter()
                .all(|path| self.shape.bound.contains(path))
    }
}

/// The rules in force, each under its key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Authority(BTreeMap<OperationKey, Rule>);

impl Authority {
    /// The rules a request is tried under, in this order: those that fix every argument first, then
    /// the others, the one that fixes more arguments before the one that fixes fewer. Of two that fix
    /// as many, the one that binds more files goes first. Where that leaves two equal, the order of
    /// their keys decides, so it is always the same.
    ///
    /// They have the request's mappings, no more fixed arguments than it has arguments, and every
    /// file it names to bind. A candidate covers nothing by being one: the request is bound under its
    /// shape, and [`Rule::covers`] decides.
    pub fn candidates(&self, request: &UseRequest) -> Vec<&Rule> {
        let mut candidates: Vec<_> = self
            .iter()
            .filter(|rule| rule.could_cover(request))
            .collect();
        candidates.sort_by_key(|rule| {
            Reverse((
                rule.shape.fixed == Fixed::All,
                rule.description.arguments.len(),
                rule.shape.bound.len(),
            ))
        });
        candidates
    }

    /// Every rule, in the order of the keys.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Rule> {
        self.0.values()
    }

    /// The rule under `key`.
    pub fn get(&self, key: OperationKey) -> Option<&Rule> {
        self.0.get(&key)
    }

    /// The rules whose use is given `secret`: the ones [`without_secret`](Self::without_secret) ends.
    pub fn naming(&self, secret: &SecretName) -> impl Iterator<Item = &Rule> {
        self.iter()
            .filter(move |rule| rule.description.mappings.name(secret))
    }

    /// These rules with `rule`, in place of the one under its key.
    #[must_use]
    pub fn with(mut self, rule: Rule) -> Self {
        self.0.insert(rule.key, rule);
        self
    }

    /// These rules without the one under `key`.
    #[must_use]
    pub fn without(mut self, key: OperationKey) -> Self {
        self.0.remove(&key);
        self
    }

    /// These rules without any whose use is given `secret`.
    #[must_use]
    pub fn without_secret(mut self, secret: &SecretName) -> Self {
        self.0
            .retain(|_, rule| !rule.description.mappings.name(secret));
        self
    }
}

#[cfg(test)]
mod tests;
