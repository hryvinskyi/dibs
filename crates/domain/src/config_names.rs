//! The names of the product's configuration variables, which are part of its published
//! configuration language: every variable is spelled `YW_<X>`, and the older spelling `DIBS_<X>`
//! of the same variable is still read.
//!
//! The rule is one function over the whole environment, read once: for each `DIBS_<X>` whose
//! `YW_<X>` is unset or blank (empty or only whitespace, which every parser treats as unset), the
//! variables to use carry `YW_<X>` with the value of `DIBS_<X>`. When both are set to the same
//! value, nothing is said. When both are set to different values, `YW_<X>` is used and the pair
//! is reported as ignored, so the caller can say so or refuse. Every other variable passes
//! through untouched and is never reported. Nothing here reads the process environment.

use std::collections::HashMap;
use std::fmt;

/// The prefix every configuration variable is spelled with.
pub const PREFIX: &str = "YW_";

/// The older prefix, read when the variable is not set under [`PREFIX`].
pub const OLD_PREFIX: &str = "DIBS_";

/// A variable read under its older name because its new name is unset or blank: `DIBS_X` read as
/// `YW_X`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReadInPlace {
    old: String,
    new: String,
}

impl ReadInPlace {
    /// The older name the value was read from (`DIBS_X`).
    pub fn old_name(&self) -> &str {
        &self.old
    }

    /// The name the value is used as (`YW_X`).
    pub fn new_name(&self) -> &str {
        &self.new
    }
}

impl fmt::Display for ReadInPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is read as {}; rename it", self.old, self.new)
    }
}

/// A variable set under both names to different values: `DIBS_X` is not read, because `YW_X` is
/// set.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ignored {
    old: String,
    new: String,
}

impl Ignored {
    /// The older name whose value is not used (`DIBS_X`).
    pub fn old_name(&self) -> &str {
        &self.old
    }

    /// The name whose value is used (`YW_X`).
    pub fn new_name(&self) -> &str {
        &self.new
    }
}

impl fmt::Display for Ignored {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is ignored because {} is set", self.old, self.new)
    }
}

/// The environment once the rule is applied, and what the rule did to it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigNames {
    /// The variables to use: the environment given, plus each `YW_<X>` taken from its
    /// `DIBS_<X>`.
    pub variables: HashMap<String, String>,
    /// The older names read in place of unset or blank new ones, each once, sorted by name.
    pub read_in_place: Vec<ReadInPlace>,
    /// The names set under both spellings with different non-blank values, sorted by name.
    pub ignored: Vec<Ignored>,
}

/// Applies the rule to `variables`, the whole environment (name → value).
pub fn resolve(variables: HashMap<String, String>) -> ConfigNames {
    let set = |value: &String| !value.trim().is_empty();
    let mut read_in_place = Vec::new();
    let mut ignored = Vec::new();
    for (old, value) in &variables {
        let Some(rest) = old.strip_prefix(OLD_PREFIX).filter(|rest| !rest.is_empty()) else {
            continue;
        };
        if !set(value) {
            continue;
        }
        let new = format!("{PREFIX}{rest}");
        match variables.get(&new).filter(|current| set(current)) {
            None => read_in_place.push(ReadInPlace {
                old: old.clone(),
                new,
            }),
            Some(current) if current != value => ignored.push(Ignored {
                old: old.clone(),
                new,
            }),
            Some(_) => {}
        }
    }
    read_in_place.sort();
    ignored.sort();
    let mut variables = variables;
    for pair in &read_in_place {
        if let Some(value) = variables.get(&pair.old).cloned() {
            variables.insert(pair.new.clone(), value);
        }
    }
    ConfigNames {
        variables,
        read_in_place,
        ignored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn read(old: &str, new: &str) -> ReadInPlace {
        ReadInPlace {
            old: old.to_owned(),
            new: new.to_owned(),
        }
    }

    fn ignored(old: &str, new: &str) -> Ignored {
        Ignored {
            old: old.to_owned(),
            new: new.to_owned(),
        }
    }

    /// One row per case: the environment, the variable looked at and the value it ends with,
    /// the older names read in place of it, and the pairs ignored.
    #[test]
    fn the_older_name_is_read_when_the_new_one_is_unset_or_blank() {
        struct Row {
            given: &'static [(&'static str, &'static str)],
            var: &'static str,
            value: Option<&'static str>,
            read: Vec<ReadInPlace>,
            ignored: Vec<Ignored>,
        }
        let rows = [
            // Only the older name: its value is used, and the pair is reported.
            Row {
                given: &[("DIBS_SERVER", "https://yw.example.com")],
                var: "YW_SERVER",
                value: Some("https://yw.example.com"),
                read: vec![read("DIBS_SERVER", "YW_SERVER")],
                ignored: vec![],
            },
            // A blank new name counts as unset.
            Row {
                given: &[
                    ("DIBS_SERVER", "https://yw.example.com"),
                    ("YW_SERVER", "  "),
                ],
                var: "YW_SERVER",
                value: Some("https://yw.example.com"),
                read: vec![read("DIBS_SERVER", "YW_SERVER")],
                ignored: vec![],
            },
            // A blank older name is not read.
            Row {
                given: &[("DIBS_SERVER", " ")],
                var: "YW_SERVER",
                value: None,
                read: vec![],
                ignored: vec![],
            },
            // Both set alike: nothing to say.
            Row {
                given: &[
                    ("DIBS_SERVER", "https://yw.example.com"),
                    ("YW_SERVER", "https://yw.example.com"),
                ],
                var: "YW_SERVER",
                value: Some("https://yw.example.com"),
                read: vec![],
                ignored: vec![],
            },
            // Both set differently: the new name wins, and the older one is reported as ignored.
            Row {
                given: &[
                    ("DIBS_SERVER", "https://old.example.com"),
                    ("YW_SERVER", "https://yw.example.com"),
                ],
                var: "YW_SERVER",
                value: Some("https://yw.example.com"),
                read: vec![],
                ignored: vec![ignored("DIBS_SERVER", "YW_SERVER")],
            },
            // Neither name: absent.
            Row {
                given: &[],
                var: "YW_SERVER",
                value: None,
                read: vec![],
                ignored: vec![],
            },
            // A name outside the prefixes passes through.
            Row {
                given: &[("HOME", "/home/alice")],
                var: "HOME",
                value: Some("/home/alice"),
                read: vec![],
                ignored: vec![],
            },
            // Two older names: two pairs, in name order.
            Row {
                given: &[("DIBS_STATE_DIR", "/state"), ("DIBS_CONFIG_DIR", "/config")],
                var: "YW_STATE_DIR",
                value: Some("/state"),
                read: vec![
                    read("DIBS_CONFIG_DIR", "YW_CONFIG_DIR"),
                    read("DIBS_STATE_DIR", "YW_STATE_DIR"),
                ],
                ignored: vec![],
            },
        ];
        for row in rows {
            let names = resolve(env(row.given));
            assert_eq!(
                names.variables.get(row.var).map(String::as_str),
                row.value,
                "{:?}",
                row.given
            );
            assert_eq!(names.read_in_place, row.read, "{:?}", row.given);
            assert_eq!(names.ignored, row.ignored, "{:?}", row.given);
        }
    }

    #[test]
    fn the_notices_name_both_variables() {
        assert_eq!(
            read("DIBS_LOG", "YW_LOG").to_string(),
            "DIBS_LOG is read as YW_LOG; rename it"
        );
        assert_eq!(
            ignored("DIBS_LOG", "YW_LOG").to_string(),
            "DIBS_LOG is ignored because YW_LOG is set"
        );
    }
}
