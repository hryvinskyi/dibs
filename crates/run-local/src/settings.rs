//! How runs work in one repository: the `[run]` table of a file in the repository's git directory.
//!
//! The file names commands that run as the person. It lies where no branch can carry it, so those
//! commands are only ever the person's own.

use serde::Deserialize;
use thiserror::Error;
use time::Duration;

use yw_domain::settings::parse_duration;
use yw_run::{Limits, LimitsError, Money};

/// How runs work in one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSettings {
    /// The host that implements; whichever is installed when none is named.
    pub implementer: Option<String>,
    /// The host that reviews; another than the implementer when one is installed and none is named.
    pub reviewer: Option<String>,
    /// What one run may take.
    pub limits: Limits,
    /// The ref a run's branch starts from and is published against.
    pub base: String,
    /// The commands an agent may run beside the checks' own.
    pub commands: Vec<String>,
    /// The environment variables its commands get beside the ones every run passes on.
    pub variables: Vec<String>,
    /// What judges the work, in the order it runs: one check at least.
    pub checks: Vec<CheckCommand>,
}

/// One check: a command that succeeds when the work holds.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckCommand {
    /// What a person calls it.
    pub name: String,
    /// The command, run by `sh` at the top of the tree.
    pub command: String,
}

/// Why the settings cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SettingsError {
    /// The text is not the table asked for.
    #[error("{0}")]
    Form(String),
    /// There is no `[run]` table, or it names no check.
    #[error(
        "run: checks is required: a [[run.checks]] table with a name and a command for each thing \
         that says whether the work holds"
    )]
    NoChecks,
    /// A check has no name or no command.
    #[error("run: every check has a name and a command")]
    EmptyCheck,
    /// Two checks have one name.
    #[error("run: two checks are named '{0}'")]
    SameName(String),
    /// The time is no duration.
    #[error("run: time '{0}' is no duration like '60m'")]
    Time(String),
    /// The base is no ref.
    #[error("run: base '{0}' is no ref a branch can start from")]
    Base(String),
    /// No run could start under the limits.
    #[error("run: {0}")]
    Limits(#[from] LimitsError),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    run: Option<Table>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    implementer: Option<String>,
    reviewer: Option<String>,
    time: Option<String>,
    rounds: Option<u32>,
    budget_usd: Option<f64>,
    base: Option<String>,
    #[serde(default)]
    commands: Vec<String>,
    #[serde(default)]
    variables: Vec<String>,
    #[serde(default)]
    checks: Vec<CheckCommand>,
}

impl RunSettings {
    /// The name of the file, in yw's own directory of the repository's git directory.
    pub const FILE: &'static str = "run.toml";

    /// Parses the file's text. Without limits of its own a run gets an hour, two fix rounds and ten
    /// dollars.
    ///
    /// # Errors
    /// [`SettingsError`] naming the first rule broken.
    pub fn parse(text: &str) -> Result<Self, SettingsError> {
        let file: File = toml::from_str(text)
            .map_err(|error| SettingsError::Form(error.message().to_owned()))?;
        let table = file.run.ok_or(SettingsError::NoChecks)?;
        let time = match table.time {
            Some(text) => parse_duration(&text).map_err(|_| SettingsError::Time(text))?,
            None => Duration::HOUR,
        };
        let base = table.base.unwrap_or_else(|| "origin/main".to_owned());
        if base.is_empty() || base.starts_with('-') || base.chars().any(char::is_whitespace) {
            return Err(SettingsError::Base(base));
        }
        check_names(&table.checks)?;
        Ok(Self {
            implementer: table.implementer,
            reviewer: table.reviewer,
            limits: Limits::new(
                time,
                table.rounds.unwrap_or(2),
                Some(Money::from_dollars(table.budget_usd.unwrap_or(10.0))),
            )?,
            base,
            commands: table.commands,
            variables: table.variables,
            checks: table.checks,
        })
    }
}

/// Whether the checks can be run and told apart.
fn check_names(checks: &[CheckCommand]) -> Result<(), SettingsError> {
    if checks.is_empty() {
        return Err(SettingsError::NoChecks);
    }
    for (at, check) in checks.iter().enumerate() {
        if check.name.trim().is_empty() || check.command.trim().is_empty() {
            return Err(SettingsError::EmptyCheck);
        }
        if checks.iter().take(at).any(|other| other.name == check.name) {
            return Err(SettingsError::SameName(check.name.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHECK: &str = "[[run.checks]]\nname = \"tests\"\ncommand = \"cargo test\"\n";

    #[test]
    fn a_check_is_all_a_repository_must_name() {
        let settings = RunSettings::parse(CHECK).unwrap();
        assert_eq!(
            settings.limits,
            Limits::new(Duration::HOUR, 2, Some(Money::from_dollars(10.0))).unwrap()
        );
        assert_eq!(settings.base, "origin/main");
        assert_eq!(settings.checks[0].command, "cargo test");
    }

    #[test]
    fn a_repository_sets_its_own_limits() {
        let settings = RunSettings::parse(&format!(
            "[run]\ntime = \"90m\"\nrounds = 0\nbudget_usd = 2.5\nbase = \"main\"\n{CHECK}"
        ))
        .unwrap();
        assert_eq!(
            settings.limits,
            Limits::new(Duration::minutes(90), 0, Some(Money::from_dollars(2.5))).unwrap()
        );
        assert_eq!(settings.base, "main");
    }

    #[test]
    fn settings_no_run_could_follow_are_refused() {
        let refused = |text: &str| RunSettings::parse(text).unwrap_err();
        assert_eq!(refused(""), SettingsError::NoChecks);
        assert_eq!(refused("[run]\nrounds = 1\n"), SettingsError::NoChecks);
        assert_eq!(
            refused(&format!("{CHECK}{CHECK}")),
            SettingsError::SameName("tests".to_owned())
        );
        assert_eq!(
            refused("[[run.checks]]\nname = \"tests\"\ncommand = \" \"\n"),
            SettingsError::EmptyCheck
        );
        let with = |line: &str| refused(&format!("[run]\n{line}\n{CHECK}"));
        assert_eq!(
            with("time = \"soon\""),
            SettingsError::Time("soon".to_owned())
        );
        assert_eq!(
            with("budget_usd = 0"),
            SettingsError::Limits(LimitsError::NoBudget)
        );
        assert_eq!(
            with("base = \"--force\""),
            SettingsError::Base("--force".to_owned())
        );
        assert!(matches!(with("budget = 3"), SettingsError::Form(_)));
    }
}
