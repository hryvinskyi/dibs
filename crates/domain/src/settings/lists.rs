//! The names a project allows for its items' modules, environments and work types.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::{ListsDocument, SettingsError};
use crate::text::is_slug;

/// The longest name a list holds, in characters.
const LONGEST_NAME: usize = 40;

/// Which of a project's lists a name belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListKind {
    /// The modules an item may belong to.
    Modules,
    /// The environments an item's symptom may be reported in.
    Environments,
    /// The kinds of work an item may be.
    WorkTypes,
}

impl ListKind {
    /// The list's name in the settings document (`modules`, `environments`, `work_types`).
    pub const fn key(self) -> &'static str {
        match self {
            Self::Modules => "modules",
            Self::Environments => "environments",
            Self::WorkTypes => "work_types",
        }
    }

    /// The list's name in a sentence (`modules`, `environments`, `work types`).
    pub const fn plural(self) -> &'static str {
        match self {
            Self::Modules => "modules",
            Self::Environments => "environments",
            Self::WorkTypes => "work types",
        }
    }

    /// The field of an item a name of the list is set on, in a sentence.
    pub const fn field(self) -> &'static str {
        match self {
            Self::Modules => "module",
            Self::Environments => "environment",
            Self::WorkTypes => "work type",
        }
    }
}

impl fmt::Display for ListKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

/// The lists a project's settings declare. A list the settings leave out is empty, and an item's
/// field of that list cannot be set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemLists {
    modules: Vec<String>,
    environments: Vec<String>,
    work_types: Vec<String>,
}

impl ItemLists {
    /// The names of one list, in the order written.
    pub fn names(&self, list: ListKind) -> &[String] {
        match list {
            ListKind::Modules => &self.modules,
            ListKind::Environments => &self.environments,
            ListKind::WorkTypes => &self.work_types,
        }
    }

    /// Whether `name` is on the list.
    pub fn contains(&self, list: ListKind, name: &str) -> bool {
        self.names(list).iter().any(|listed| listed == name)
    }

    /// The lists written back as they are written.
    pub(super) fn to_document(&self) -> ListsDocument {
        ListsDocument {
            modules: self.modules.clone(),
            environments: self.environments.clone(),
            work_types: self.work_types.clone(),
        }
    }
}

/// Whether a text has the shape of a listed name: 1 to 40 characters, lowercase ASCII letters,
/// digits and dashes, starting with a letter or a digit.
pub(crate) fn is_list_name(text: &str) -> bool {
    is_slug(text, LONGEST_NAME, &['-'])
}

/// Validates the lists as written: every name 1 to 40 lowercase letters, digits or dashes, and
/// each once in its list.
pub(super) fn parse_lists(document: &ListsDocument) -> Result<ItemLists, SettingsError> {
    Ok(ItemLists {
        modules: parse_list(ListKind::Modules, &document.modules)?,
        environments: parse_list(ListKind::Environments, &document.environments)?,
        work_types: parse_list(ListKind::WorkTypes, &document.work_types)?,
    })
}

fn parse_list(list: ListKind, written: &[String]) -> Result<Vec<String>, SettingsError> {
    let mut names: Vec<String> = Vec::with_capacity(written.len());
    for text in written {
        if !is_list_name(text) {
            return Err(SettingsError::ListName {
                list,
                text: text.clone(),
            });
        }
        if names.contains(text) {
            return Err(SettingsError::DuplicateListName {
                list,
                name: text.clone(),
            });
        }
        names.push(text.clone());
    }
    Ok(names)
}
