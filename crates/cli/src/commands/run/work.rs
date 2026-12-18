//! Starting, resuming and following runs.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use rand::RngExt as _;

use yw_client::api::{ClaimRequest, EvidenceRequest, ReviewRequest};
use yw_client::git_dirs::GitDirs;
use yw_client::paths::{own_dir, plain};
use yw_client::private_file::Principal;
use yw_domain::item::ItemKey;
use yw_run::{
    AgentProgram, Failure as RunFailure, Forge, ItemBrief, Limit, PrState, Run, RunKey, Spent,
    State, Step,
};
use yw_run_local::{
    Agents, Checker, Environment, GhForge, Progress, Publisher, Rounds, RunSettings, Trees,
    branch_for,
};

use super::journal::{Journal, Record};
use crate::commands::check::push::{PushedTo, check_push};
use crate::commands::work::branch::{self, NamedBranch};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};
use crate::hosts;

/// The program a run reaches GitHub through, as the person signed in to it.
const GH: &str = "gh";

/// Starts a run of the item `key`, its claim declaring the item's areas and `areas`.
///
/// # Errors
/// A [`Failure`] when the run cannot start; one that started ends in its journal instead.
pub async fn start(key: &ItemKey, areas: Vec<String>, ctx: &Context) -> Result<(), Failure> {
    let dirs = GitDirs::around(&ctx.cwd).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            "Run yw run in a checkout of the repository the item is about.",
        )
    })?;
    let checkout = dirs
        .main_work_tree()
        .unwrap_or_else(|| dirs.work_tree().to_path_buf());
    let settings = settings(&dirs)?;
    let connection = ctx.connect().await?;
    let item = connection.resolve(key).await?;
    let detail = connection
        .client
        .item(item)
        .await
        .map_err(|error| connection.failed(error))?;
    let declared: BTreeSet<String> = detail
        .item
        .areas_hint
        .iter()
        .map(ToString::to_string)
        .chain(areas)
        .collect();
    let key = RunKey::parse(&format!(
        "r-{:012x}",
        rand::rng().random::<u64>() & 0xffff_ffff_ffff
    ))
    .map_err(|error| Failure::config("no_run_key", sentence(&error.to_string())))?;
    let record = Record {
        title: detail.item.title.to_string(),
        text: detail
            .context
            .as_ref()
            .map(|context| context.summary.clone())
            .unwrap_or_default(),
        checkout,
        areas: declared.into_iter().collect(),
        progress: Progress {
            run: Run::new(key.clone(), item, settings.limits),
            session: None,
            summary: String::new(),
        },
        told: false,
    };
    let journal = Journal::of(connection.state.runs(), &key, principal(ctx));
    journal
        .write(&record)
        .map_err(|error| unwritable(&key, &error))?;
    journal.note(&format!("started for #{item}"));
    println!("Run {key} of #{item} started; yw run log {key} shows what it does.");
    drive(&connection, &journal, record, &settings, ctx).await
}

/// Goes on with the run `key` where it stopped.
///
/// # Errors
/// A [`Failure`] when there is no such run, or it cannot go on.
pub async fn resume(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let record = read(&journal, key)?;
    let state = record.progress.run.state();
    if !state.is_working() && record.told {
        println!(
            "Run {key} is {}: there is nothing to go on with.",
            state.name()
        );
        return Ok(());
    }
    let dirs = GitDirs::at(&record.checkout).ok_or_else(|| {
        Failure::config(
            "no_checkout",
            format!(
                "The checkout of run {key}, {}, is gone.",
                record.checkout.display()
            ),
        )
    })?;
    let settings = settings(&dirs)?;
    journal.note("resumed");
    drive(&connection, &journal, record, &settings, ctx).await
}

/// Lists the runs on this machine, and settles each whose pull request was merged or closed.
///
/// # Errors
/// A [`Failure`] when the server cannot be reached.
pub async fn status(ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let journals = Journal::all(connection.state.runs(), &principal(ctx));
    if journals.is_empty() {
        println!("No runs on this machine.");
        return Ok(());
    }
    for journal in journals {
        let mut record = match journal.read() {
            Ok(record) => record,
            Err(error) => {
                tracing::debug!(error = %error, "a run's journal could not be read");
                continue;
            }
        };
        if let State::WaitingForPerson(pull_request) = record.progress.run.state().clone() {
            let forge = GhForge::new(Path::new(GH), &record.checkout);
            match forge.state(&pull_request) {
                Ok(PrState::Open) => {}
                Ok(PrState::Merged) => {
                    let evidence = EvidenceRequest {
                        evidence: evidence(&record, &pull_request.to_string()),
                    };
                    let finished = connection.client.finish(record.item(), &evidence).await;
                    if let Err(error) = finished {
                        let failure = connection.failed(error);
                        println!(
                            "{} could not be completed: {}",
                            record.item(),
                            failure.message
                        );
                        continue;
                    }
                    record.progress.run = settle(&record.progress.run, Step::Merged);
                    journal.note(&format!("{pull_request} merged; #{} done", record.item()));
                }
                Ok(PrState::Closed) => {
                    if let Err(error) = connection.client.release(record.item()).await {
                        tracing::debug!(error = %error, "a closed run's claim could not be released");
                    }
                    record.progress.run = settle(&record.progress.run, Step::Closed);
                    journal.note(&format!("{pull_request} closed without a merge"));
                }
                Err(error) => journal.note(&format!("{pull_request} could not be read: {error}")),
            }
            if let Err(error) = journal.write(&record) {
                tracing::debug!(error = %error, "a run's journal could not be written");
            }
        }
        println!("{}", line(&record));
    }
    Ok(())
}

/// Prints the log of the run `key`.
///
/// # Errors
/// A [`Failure`] when there is no such run.
pub fn log(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let locations = ctx.locations()?;
    let runs = Journal::all_under(locations.state_dir(), key, principal(ctx));
    let text = runs
        .iter()
        .find_map(|journal| journal.log().ok())
        .ok_or_else(|| no_run(key))?;
    print!("{text}");
    Ok(())
}

/// Does the run's work from its state on, writing it down after each piece, and tells the server
/// how it ended.
async fn drive(
    connection: &Connection,
    journal: &Journal,
    mut record: Record,
    settings: &RunSettings,
    ctx: &Context,
) -> Result<(), Failure> {
    let trees = Trees::new(&record.checkout, &runs_root(&record.checkout));
    if *record.progress.run.state() == State::Preparing {
        let step = prepare(connection, &trees, &record, settings, ctx).await;
        record.progress.run = settle(&record.progress.run, step);
        save(journal, &record);
    }
    if record.progress.run.state().is_working() {
        let implementer = program(settings.implementer.as_deref())?;
        let reviewer = match settings.reviewer.as_deref() {
            Some(name) => program(Some(name))?,
            None => implementer,
        };
        let own = |name: &str| ctx.var(name).map(OsString::from);
        let agents = Agents::new(Environment::new(&own, &settings.variables), Agents::GRACE);
        let checker = Checker::new(Environment::new(&own, &settings.variables), Agents::GRACE);
        let forge = GhForge::new(Path::new(GH), &record.checkout);
        let publisher = Publisher::new(&trees, &forge);
        let records = journal.records();
        let rounds = Rounds {
            agents: &agents,
            checker: &checker,
            trees: &trees,
            publisher: &publisher,
            implementer,
            reviewer,
            settings,
            records: &records,
        };
        let (title, text) = (record.title.clone(), record.text.clone());
        let item = ItemBrief {
            id: record.item(),
            title: &title,
            text: &text,
        };
        let progress = record.progress.clone();
        // The rounds wait on processes for as long as the run's time; nothing else runs meanwhile.
        record.progress = rounds.work(&item, progress, &mut |progress| {
            record.progress = progress.clone();
            save(journal, &record);
        });
    }
    if !record.told {
        tell(connection, &trees, journal, &mut record).await;
        save(journal, &record);
    }
    println!("{}", line(&record));
    Ok(())
}

/// The run's tree, a branch the member may push, and its claim; the step that says how that went.
async fn prepare(
    connection: &Connection,
    trees: &Trees,
    record: &Record,
    settings: &RunSettings,
    ctx: &Context,
) -> Step {
    let run = &record.progress.run;
    let made = branch_for(
        &connection.me.member.handle,
        &run.item().to_string(),
        &record.title,
    )
    .and_then(|branch| trees.make(run.key(), &branch, &settings.base));
    let place = match made {
        Ok(place) => place,
        Err(error) => return broken(format!("its tree could not be made: {error}")),
    };
    // The push of a run runs no hook among its tree's files, so yw's own check of the push is
    // made here, before anything is claimed.
    let push = format!(
        "refs/heads/{0} {1} refs/heads/{0} {1}\n",
        place.branch,
        "0".repeat(40)
    );
    let to = PushedTo {
        remote: Some("origin"),
        url: None,
    };
    if let Err(refusal) = check_push(&push, to, ctx).await {
        if let Err(error) = trees.remove(&place.tree) {
            tracing::debug!(error = %error, "a refused run's tree could not be removed");
        }
        return broken(format!("its branch cannot be pushed: {}", refusal.message));
    }
    let claimed = async {
        let named = NamedBranch::parse(place.branch.as_str())
            .map_err(|error| Failure::config("invalid_branch", error.to_string()))?;
        let branches = branch::branches(&[named], connection, &connection.me)?;
        let session = connection.session().await?;
        connection
            .client
            .claim(
                run.item(),
                &ClaimRequest {
                    session_id: session,
                    areas: record.areas.clone(),
                    wide: None,
                    kind: None,
                    branches,
                },
            )
            .await
            .map_err(|error| connection.failed(error))
    }
    .await;
    match claimed {
        Ok(_) => Step::Prepared(place),
        Err(failure) => {
            if let Err(error) = trees.remove(&place.tree) {
                tracing::debug!(error = %error, "an unclaimed run's tree could not be removed");
            }
            broken(format!(
                "the item could not be claimed: {}",
                failure.message
            ))
        }
    }
}

/// Tells the server how the run's work ended, and lets its tree go, keeping its branch.
async fn tell(connection: &Connection, trees: &Trees, journal: &Journal, record: &mut Record) {
    let run = &record.progress.run;
    let item = run.item();
    let told = match run.state() {
        State::WaitingForPerson(pull_request) => {
            let request = ReviewRequest {
                pr: pull_request.clone(),
                more: false,
                head: run.workplace().map(|place| place.branch.clone()),
            };
            connection.client.review(item, &request).await.map(|_| ())
        }
        State::Failed(_) | State::Stopped => {
            if let Some(place) = run.workplace()
                && let Err(error) = trees.commit(&place.tree, "Work left when the run ended")
            {
                journal.note(&format!("the work left could not be committed: {error}"));
            }
            connection.client.release(item).await.map(|_| ())
        }
        _ => return,
    };
    match told {
        Ok(()) => record.told = true,
        Err(error) => {
            let failure = connection.failed(error);
            if run.workplace().is_none() {
                record.told = true;
            }
            journal.note(&format!(
                "the server could not be told: {}",
                failure.message
            ));
            return;
        }
    }
    if let Some(place) = run.workplace()
        && let Err(error) = trees.remove(&place.tree)
    {
        journal.note(&format!("its tree could not be removed: {error}"));
    }
}

/// The run after `step`; a step its state cannot take ends it.
fn settle(run: &Run, step: Step) -> Run {
    match run.after(step, Spent::default()) {
        Ok(next) => next,
        Err(refused) => run
            .after(
                Step::Failed(RunFailure::Broken(refused.to_string())),
                Spent::default(),
            )
            .unwrap_or_else(|_| run.clone()),
    }
}

fn broken(why: String) -> Step {
    Step::Failed(RunFailure::Broken(why))
}

/// Writes the run down and notes its state; a journal that cannot be written loses the step, and
/// the run is picked up again from the one before.
fn save(journal: &Journal, record: &Record) {
    if let Err(error) = journal.write(record) {
        tracing::debug!(error = %error, "a run's journal could not be written");
    }
    journal.note(&describe(record.progress.run.state()));
}

/// The repository's settings for runs.
fn settings(dirs: &GitDirs) -> Result<RunSettings, Failure> {
    let path = own_dir(&plain(dirs.common_dir())).join(RunSettings::FILE);
    let text = fs::read_to_string(&path).map_err(|_| {
        Failure::config(
            "no_run_settings",
            format!(
                "{} does not exist. Name at least the check that says whether the work holds:\n\n\
                 [[run.checks]]\nname = \"tests\"\ncommand = \"cargo test\"",
                path.display()
            ),
        )
    })?;
    RunSettings::parse(&text).map_err(|error| {
        Failure::config(
            "invalid_run_settings",
            format!("{} is not valid: {error}", path.display()),
        )
    })
}

/// The program `run.toml` names, or the first one yw can run unattended.
fn program(name: Option<&str>) -> Result<&'static dyn AgentProgram, Failure> {
    let names = hosts::agent_program_names();
    let name = name.or_else(|| names.first().copied()).unwrap_or_default();
    hosts::agent_program(name).ok_or_else(|| {
        Failure::config(
            "unknown_agent_program",
            format!(
                "run.toml names the program {name}; yw runs {} unattended.",
                names.join(", ")
            ),
        )
    })
}

/// Where the trees of a checkout's runs lie: beside it, as `<checkout>-runs`.
fn runs_root(checkout: &Path) -> PathBuf {
    let mut name = checkout
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push("-runs");
    checkout.with_file_name(name)
}

/// What the item is told when its pull request merged.
fn evidence(record: &Record, pull_request: &str) -> String {
    let run = &record.progress.run;
    let mut text = format!(
        "Merged {pull_request}, made by yw run {}.",
        run.key().as_str()
    );
    if let Some(checks) = run.checks() {
        let names: Vec<&str> = checks
            .all()
            .iter()
            .map(|check| check.name.as_str())
            .collect();
        let _ = write!(text, " The checks {} passed on it,", names.join(", "));
        text.push_str(" and a reviewer that did not write it approved it.");
    }
    text
}

/// One line for the run: its key, its item, where it stands, what it took.
fn line(record: &Record) -> String {
    let run = &record.progress.run;
    let minutes = run.spent().worked().whole_minutes();
    let cost = run.spent().cost().map_or_else(
        || "cost unknown".to_owned(),
        |cost| {
            format!(
                "${}.{:02}",
                cost.micros() / 1_000_000,
                cost.micros() % 1_000_000 / 10_000
            )
        },
    );
    format!(
        "{}  #{}  {}  {minutes} min, {cost}",
        run.key().as_str(),
        run.item(),
        describe(run.state())
    )
}

/// Where a run stands, as a person reads it.
fn describe(state: &State) -> String {
    match state {
        State::WaitingForPerson(pull_request) => format!("waits for you on {pull_request}"),
        State::Merged(pull_request) => format!("merged as {pull_request}"),
        State::Rejected(pull_request) => format!("{pull_request} was closed without a merge"),
        State::Failed(RunFailure::Limit(Limit::Time)) => "failed: its time was up".to_owned(),
        State::Failed(RunFailure::Limit(Limit::Budget)) => {
            "failed: its budget was spent".to_owned()
        }
        State::Failed(RunFailure::NoRoundsLeft) => {
            "failed: the work was still sent back when its fix rounds were spent".to_owned()
        }
        State::Failed(RunFailure::ReviewerChangedTheWork) => {
            "failed: the reviewer changed the work".to_owned()
        }
        State::Failed(RunFailure::Broken(why)) => format!("failed: {why}"),
        other => other.name().replace('_', " "),
    }
}

fn read(journal: &Journal, key: &RunKey) -> Result<Record, Failure> {
    journal.read().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => no_run(key),
        _ => Failure::config(
            "unreadable_run",
            sentence(&format!("run {} cannot be read: {error}", key.as_str())),
        ),
    })
}

fn no_run(key: &RunKey) -> Failure {
    Failure::config(
        "no_such_run",
        format!(
            "There is no run {} on this machine; yw run status lists them.",
            key.as_str()
        ),
    )
}

fn unwritable(key: &RunKey, error: &std::io::Error) -> Failure {
    Failure::config(
        "unwritable_run",
        sentence(&format!(
            "run {} cannot be written down: {error}",
            key.as_str()
        )),
    )
}

fn principal(ctx: &Context) -> Principal {
    Principal::from_env(&|name| ctx.var(name))
}
