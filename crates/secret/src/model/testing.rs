//! One operation the tests of the model start from, with every part a key is made of, and the
//! changes a test makes to it.

use std::num::NonZeroUsize;

use time::OffsetDateTime;

use crate::model::*;

/// A file by its real path and what it holds.
pub(crate) type SampleFile = (&'static str, &'static str);

/// An operation described part by part.
#[derive(Clone)]
pub(crate) struct Sample {
    pub(crate) program: SampleFile,
    pub(crate) interpreter: Option<(SampleFile, Option<&'static str>)>,
    pub(crate) arguments: Vec<(&'static str, Option<SampleFile>)>,
    pub(crate) fixed: Fixed,
    pub(crate) folder: &'static str,
    pub(crate) mappings: Vec<(&'static str, &'static str)>,
    pub(crate) bound: Vec<SampleFile>,
}

pub(crate) fn path(text: &str) -> AbsolutePath {
    AbsolutePath::parse(text).unwrap()
}

pub(crate) fn secret(text: &str) -> SecretName {
    SecretName::parse(text).unwrap()
}

pub(crate) fn first(count: usize) -> Fixed {
    Fixed::First(NonZeroUsize::new(count).unwrap())
}

pub(crate) fn file((at, content): SampleFile) -> BoundFile {
    BoundFile {
        real_path: path(at),
        digest: Digest::of(content.as_bytes()),
    }
}

fn shown(content: &str) -> ShownText {
    ShownText::of(content.as_bytes(), content.len() as u64)
}

impl Sample {
    /// A script with an argument for its interpreter, a file among its arguments, two secrets and
    /// a bound file, every argument fixed.
    pub(crate) fn usual() -> Self {
        Self {
            program: ("/opt/tools/deploy.sh", "deploy script"),
            interpreter: Some((("/bin/bash", "bash"), Some("-e"))),
            arguments: vec![
                ("--target", None),
                ("hosts.conf", Some(("/work/widgets/hosts.conf", "hosts"))),
            ],
            fixed: Fixed::All,
            folder: "/work/widgets",
            mappings: vec![("API_TOKEN", "api-token"), ("PASS", "deploy-password")],
            bound: vec![("/etc/tool.conf", "tool configuration")],
        }
    }

    /// This sample after a change.
    pub(crate) fn with(&self, change: impl FnOnce(&mut Self)) -> Self {
        let mut changed = self.clone();
        change(&mut changed);
        changed
    }

    /// The request that asks for it.
    pub(crate) fn request(&self) -> UseRequest {
        UseRequest::new(UseRequestParts {
            program: self.program.0.to_owned(),
            arguments: self
                .arguments
                .iter()
                .map(|(t, _)| (*t).to_owned())
                .collect(),
            folder: path(self.folder),
            mappings: mappings(&self.mappings),
            bind: self.bound.iter().map(|(at, _)| path(at)).collect(),
            asker: None,
        })
        .unwrap()
    }

    /// What a binder finds for it.
    pub(crate) fn found(&self) -> Found {
        let count = match self.fixed {
            Fixed::All => self.arguments.len(),
            Fixed::First(count) => count.get(),
        };
        Found {
            program: file(self.program),
            script: self.interpreter.map(|(interpreter, argument)| Script {
                interpreter: Interpreter {
                    file: file(interpreter),
                    argument: argument.map(str::to_owned),
                },
                text: shown(self.program.1),
            }),
            arguments: self.arguments[..count]
                .iter()
                .map(|(text, named)| match named {
                    Some(named) => Argument::naming(*text, file(*named), shown(named.1)),
                    None => Argument::plain(*text),
                })
                .collect(),
            folder: path(self.folder),
            bound: self.bound.iter().copied().map(file).collect(),
        }
    }

    pub(crate) fn bind(&self) -> BoundUse {
        BoundUse::new(&self.request(), self.fixed, self.found()).unwrap()
    }

    /// The rule kept when it is approved with the strict permissions.
    pub(crate) fn rule(&self) -> Rule {
        Rule::of(
            &self.bind(),
            Permissions::default(),
            OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
        )
    }
}

pub(crate) fn mappings(pairs: &[(&str, &str)]) -> Mappings {
    Mappings::new(pairs.iter().map(|(variable, name)| Mapping {
        variable: VariableName::parse(variable).unwrap(),
        secret: secret(name),
    }))
    .unwrap()
}
