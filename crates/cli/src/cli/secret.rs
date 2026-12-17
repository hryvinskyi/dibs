//! `yw secret` as clap reads it.
//!
//! Whoever types these commands may be the agent a value is kept from, so nothing here takes a value,
//! gives one or asks for one: a secret is named, and its value is typed in a window of the host
//! process. What a request cannot ask for, the help says the person chooses.

use std::path::PathBuf;

use clap::{Args, Subcommand};

use yw_secret::model::{ItemLabel, Mapping, OperationKey, Reason, RunId, SecretName, VariableName};

/// `yw secret`.
#[derive(Debug, Subcommand)]
pub enum SecretCommand {
    /// List the names of the secrets.
    List,
    /// Open a window in which the person types the value of a secret, new or in place of another.
    ///
    /// Nothing is read here, from the terminal or from a pipe. Every rule that names the secret ends,
    /// so its next runs are approved again.
    Set(SecretSetArgs),
    /// Say whether a run would go ahead unasked, would be put to the person, or cannot run.
    ///
    /// Nothing runs, nobody is asked and nothing is recorded. Exits 1 when it cannot run, and says why.
    Check(SecretUseArgs),
    /// Run a program with secrets, once a rule covers it or the person approves it.
    ///
    /// In the window that opens the person chooses how long the approval holds, whether other
    /// arguments may follow the first ones, how the program gets the values, and whether its output
    /// comes back here or stays private. The program reads each value from the descriptor whose number
    /// is in YW_SECRET_FD_<NAME>, or finds it in the variable <NAME> where the person chose that. It
    /// gets no standard input.
    ///
    /// Exits with the program's own status (128 and the number of the signal that ended it), 1 when
    /// the run was refused or failed, 2 for a wrong command line, 3 when no host process answers.
    /// Standard error says which of them it was.
    Run(SecretRunArgs),
    /// The rules that let a run go ahead without asking.
    #[command(subcommand)]
    Rules(SecretRulesCommand),
    /// Show the journal: what was asked, approved, refused, run and set, the oldest entry first.
    ///
    /// Exits 1 when the journal was changed by anything but the host process, and says where.
    Log(SecretLogArgs),
}

/// `yw secret set`.
#[derive(Debug, Args)]
pub struct SecretSetArgs {
    /// The secret's name (`deploy-token`): lowercase letters, digits, `-`, `_` and `.`.
    #[arg(value_parser = SecretName::parse)]
    pub name: SecretName,
}

/// What a run or a check is about.
#[derive(Debug, Args)]
pub struct SecretUseArgs {
    /// The name the program looks for, and the name of the secret it finds there
    /// (`TOKEN=deploy-token`). Give it once for each secret.
    #[arg(long = "env", value_name = "NAME=SECRET", required = true, value_parser = parse_mapping)]
    pub mappings: Vec<Mapping>,
    /// A file the program depends on, such as its configuration. When it changes, the person is asked
    /// again. Give it once for each file.
    #[arg(long, value_name = "FILE")]
    pub bind: Vec<PathBuf>,
    /// The program and its arguments, after `--`.
    #[arg(last = true, required = true, num_args = 1.., value_name = "PROGRAM")]
    pub command: Vec<String>,
}

/// `yw secret run`.
#[derive(Debug, Args)]
pub struct SecretRunArgs {
    /// What to run, and with which secrets.
    #[command(flatten)]
    pub request: SecretUseArgs,
    /// Why, in your words. The person reads it in the window, marked as yours.
    #[arg(long, value_parser = Reason::parse)]
    pub reason: Reason,
    /// The work item the run is for, by which `yw secret log --summary` finds it.
    #[arg(long, value_parser = ItemLabel::parse)]
    pub item: Option<ItemLabel>,
}

/// `yw secret rules`.
#[derive(Debug, Subcommand)]
pub enum SecretRulesCommand {
    /// List the rules, the saved ones and those for a task: what each covers and permits, and its key.
    List,
    /// End a rule, so that the person is asked again.
    Revoke(SecretRevokeArgs),
}

/// `yw secret rules revoke`.
#[derive(Debug, Args)]
pub struct SecretRevokeArgs {
    /// The rule's key, as `yw secret rules list` shows it.
    #[arg(value_parser = OperationKey::parse)]
    pub key: OperationKey,
}

/// `yw secret log`.
#[derive(Debug, Args)]
pub struct SecretLogArgs {
    /// Show only how many entries of each kind name a work item, and the keys of its operations: no
    /// name of a secret, host, path or argument. It can be handed on as evidence.
    #[arg(long, requires = "item")]
    pub summary: bool,
    /// The work item of the summary, written as the runs gave it.
    #[arg(long, requires = "summary", value_parser = ItemLabel::parse)]
    pub item: Option<ItemLabel>,
    /// Have the private output of a run shown to the person, in a window of the host process. Nothing
    /// of it is shown here.
    #[arg(long, value_name = "RUN", conflicts_with_all = ["summary", "item"], value_parser = RunId::parse)]
    pub open: Option<RunId>,
}

/// `NAME=SECRET`.
fn parse_mapping(text: &str) -> Result<Mapping, String> {
    let (variable, secret) = text
        .split_once('=')
        .ok_or("write the variable and the secret's name as NAME=SECRET")?;
    Ok(Mapping {
        variable: VariableName::parse(variable).map_err(|error| error.to_string())?,
        secret: SecretName::parse(secret).map_err(|error| error.to_string())?,
    })
}

#[cfg(test)]
mod tests;
