//! Running a program with secrets.

mod reason;

use std::sync::Arc;

use self::reason::reason;
use super::covering::{Covered, Covering, Found, Ground, Prepared};
use super::journaling::{Book, Journaling};
use super::person::{PersonDesk, Turn};
use super::task_rules::TaskRules;
use super::vault_desk::{VaultDesk, VaultStep};
use super::{Changed, Dependencies, SecretError, draw};
use crate::model::{
    BoundUse, Declined, Ended, Fixed, JournalEvent, JournaledUse, Output, Permissions, ProcessId,
    ProcessIdentity, ProgramOutput, Redactor, Rule, RunEnd, RunId, RunRequest, RunValues, Scope,
    StrippedOutput, VaultDocument,
};
use crate::ports::{
    ApprovalAsk, Approver, Authenticator, Clock, JournalUnavailable, LaunchError, LaunchOrder,
    Launcher, OutputStore, Random, Withdrawal,
};

/// A program ran to its end. It did so also when what followed failed, and then this says both: an
/// error in its place would have the program run again.
#[derive(Debug)]
pub struct Ran {
    /// The run, to open its private output by.
    pub run: RunId,
    /// How the program ended.
    pub ended: Ended,
    /// What became of what it wrote.
    pub output: RanOutput,
    /// Why the journal does not say how the run ended, for the host process's log. That the program was
    /// started stands there.
    pub unrecorded: Option<JournalUnavailable>,
}

/// What became of a program's output.
#[derive(Debug)]
pub enum RanOutput {
    /// It is kept for the person to open. The one who asked is told nothing of it.
    Kept,
    /// It was to be kept for the person and is lost. The reason is for the host process's log.
    NotKept(SecretError),
    /// The person permitted it to be returned, and the values are taken out of it.
    Returned(StrippedOutput),
}

/// Runs a program with secrets when a rule covers it, or when the person says so.
///
/// Between any two steps of a run the one who asked can be gone, and other requests can set a secret,
/// approve a rule or end one. So what a run starts on is looked at once more, in one step, right before
/// the start.
pub struct RunWithSecret {
    covering: Arc<Covering>,
    vault: Arc<VaultDesk>,
    person: Arc<PersonDesk>,
    tasks: Arc<TaskRules>,
    journal: Arc<Journaling>,
    approver: Arc<dyn Approver>,
    authenticator: Arc<dyn Authenticator>,
    launcher: Arc<dyn Launcher>,
    outputs: Arc<dyn OutputStore>,
    clock: Arc<dyn Clock>,
    random: Arc<dyn Random>,
}

/// One request to run, as it arrived.
struct Call<'a> {
    run: RunId,
    request: &'a RunRequest,
    asker: Option<ProcessIdentity>,
    withdrawal: &'a Withdrawal,
}

impl Call<'_> {
    /// What the journal says of `bound` for this request.
    fn used(&self, bound: &BoundUse) -> JournaledUse {
        JournaledUse::of(bound, self.run, self.request.item.clone())
    }
}

/// Who keeps the rule an approval makes.
enum Keeper {
    Nobody,
    Task(ProcessIdentity),
    Vault,
}

/// What the person approved and confirmed.
struct Approved {
    bound: BoundUse,
    permissions: Permissions,
    scope: Scope,
    keeper: Keeper,
}

impl RunWithSecret {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            covering: deps.covering.clone(),
            vault: deps.vault.clone(),
            person: deps.person.clone(),
            tasks: deps.tasks.clone(),
            journal: deps.journal.clone(),
            approver: deps.approver.clone(),
            authenticator: deps.authenticator.clone(),
            launcher: deps.launcher.clone(),
            outputs: deps.outputs.clone(),
            clock: deps.clock.clone(),
            random: deps.random.clone(),
        }
    }

    /// Runs what `request` asks for and waits until it ends. `caller` is the process the request came
    /// from, as the system says it; without one, no rule for a task covers the run and none is offered.
    ///
    /// # Errors
    /// Any [`SecretError`] but those about outputs and listed rules. The program did not start then.
    pub fn execute(
        &self,
        request: &RunRequest,
        caller: Option<ProcessId>,
        withdrawal: &Withdrawal,
    ) -> Result<Ran, SecretError> {
        let call = Call {
            run: RunId::from_bytes(*draw(&*self.random)?),
            request,
            asker: self.covering.asker(&request.request, caller),
            withdrawal,
        };
        let Prepared { book, found } = self.prepare(&call)?;
        match found {
            Found::Covered(covered) => self.start(&call, &book, *covered),
            Found::Open { bound, values } => {
                // They may be others by the time the person is asked, and are read anew then.
                drop(values);
                let (book, covered) = self.approve(&call, &book, &bound)?;
                self.start(&call, &book, covered)
            }
        }
    }

    fn prepare(&self, call: &Call<'_>) -> Result<Prepared, SecretError> {
        self.covering
            .prepare(&call.request.request, call.asker.as_ref())
    }

    /// Asks the person about `first`, the use as it was on arrival, and keeps the rule they choose. The
    /// turn lasts until that rule is kept, so a like request that waits is covered by it.
    fn approve(
        &self,
        call: &Call<'_>,
        book: &Book,
        first: &BoundUse,
    ) -> Result<(Book, Covered), SecretError> {
        let turn = self
            .person
            .turn(call.withdrawal)
            .map_err(|error| self.refused(book, call.used(first), error))?;
        // While this one waited, a rule may have been approved, a secret set or a file changed.
        let Prepared { book, found } = self.prepare(call)?;
        let (bound, values) = match found {
            Found::Covered(covered) => return Ok((book, *covered)),
            Found::Open { bound, values } => (bound, values),
        };
        let used = call.used(&bound);
        self.journal
            .write(&book, JournalEvent::Asked(used.clone()))?;
        let approved = self
            .answer(call, &turn, &bound, &used)
            .map_err(|declined| self.refused(&book, used, declined.into()))?;

        let used = call.used(&approved.bound);
        self.journal.write(
            &book,
            JournalEvent::Approved {
                used: used.clone(),
                scope: approved.scope,
            },
        )?;
        let covered = self
            .grant(&book, &used, approved, values)
            .map_err(|error| self.not_started(&book, used, error))?;
        Ok((book, covered))
    }

    /// The person's choice for `bound`, confirmed by their authentication.
    fn answer(
        &self,
        call: &Call<'_>,
        turn: &Turn<'_>,
        bound: &BoundUse,
        used: &JournaledUse,
    ) -> Result<Approved, Declined> {
        let ask = ApprovalAsk {
            bound,
            reason: &call.request.reason,
            task: call.asker.as_ref(),
        };
        let approval =
            turn.ask(|limit, withdrawal| self.approver.approve(&ask, limit, withdrawal))?;
        // A choice the window does not offer is none.
        let keeper = match (approval.scope, &call.asker) {
            (Scope::Once, _) => Keeper::Nobody,
            (Scope::Task, Some(process)) => Keeper::Task(process.clone()),
            (Scope::Task, None) => return Err(Declined::Refused),
            (Scope::Always, _) => Keeper::Vault,
        };
        let bound = match approval.fixed {
            Fixed::All => bound.clone(),
            Fixed::First(count) => bound.keeping_first(count).map_err(|_| Declined::Refused)?,
        };
        let reason = reason(&bound, &used.secrets, &approval);
        turn.ask(|limit, withdrawal| self.authenticator.confirm(&reason, limit, withdrawal))?;
        Ok(Approved {
            bound,
            permissions: approval.permissions,
            scope: approval.scope,
            keeper,
        })
    }

    /// What `approved` allows to start, its rule kept when it makes one. `values` are the secrets as
    /// they were when the person was asked.
    fn grant(
        &self,
        book: &Book,
        used: &JournaledUse,
        approved: Approved,
        values: RunValues,
    ) -> Result<Covered, SecretError> {
        let Approved {
            bound,
            permissions,
            keeper,
            ..
        } = approved;
        let rule = || Rule::of(&bound, permissions, self.clock.now());
        let ground = match keeper {
            Keeper::Nobody => Ground::Once {
                permissions,
                values,
            },
            Keeper::Task(process) => {
                self.keep_rule(book, used, &bound, &values, |_, _| {
                    self.tasks.keep(&process, rule());
                    Ok(())
                })?;
                Ground::Task(process)
            }
            Keeper::Vault => {
                self.keep_rule(book, used, &bound, &values, |step, document| {
                    step.replace(&document.with_rule(rule()))
                })?;
                Ground::Saved
            }
        };
        Ok(Covered { bound, ground })
    }

    /// Keeps a rule by `keep`, in one step with a look at the vault: a rule over other values than
    /// those the person was asked over would be older than the values it covers.
    fn keep_rule(
        &self,
        book: &Book,
        used: &JournaledUse,
        bound: &BoundUse,
        asked_over: &RunValues,
        keep: impl FnOnce(&VaultStep<'_>, VaultDocument) -> Result<(), SecretError>,
    ) -> Result<(), SecretError> {
        let step = self.vault.step();
        let document = step.open()?.ok_or(Changed::Secret)?;
        let values = document.values_for(bound.mappings()).ok();
        if values.as_ref() != Some(asked_over) {
            return Err(Changed::Secret.into());
        }
        self.journal
            .write(book, JournalEvent::RuleSaved(used.clone()))?;
        keep(&step, document)
    }

    /// Starts what is covered, and sees to what it leaves.
    fn start(&self, call: &Call<'_>, book: &Book, covered: Covered) -> Result<Ran, SecretError> {
        let used = call.used(&covered.bound);
        self.journal
            .write(book, JournalEvent::Starting(used.clone()))?;
        let (ended, written) = match self.launch(call, covered) {
            Ok(over) => over,
            Err(error) => return Err(self.not_started(book, used, error)),
        };
        let how = RunEnd::Program(ended);
        let unrecorded = self
            .journal
            .write(book, JournalEvent::Ended { used, how })
            .err();
        let output = match written {
            Written::Returned(output) => RanOutput::Returned(output),
            Written::Private(output) => match self.keep(call.run, &output) {
                Ok(()) => RanOutput::Kept,
                Err(error) => RanOutput::NotKept(error),
            },
        };
        Ok(Ran {
            run: call.run,
            ended,
            output,
            unrecorded,
        })
    }

    /// Gives the program the values and waits for its end. They are wiped when this returns, and so are
    /// those the person was asked over.
    fn launch(&self, call: &Call<'_>, covered: Covered) -> Result<(Ended, Written), SecretError> {
        let (permissions, values) = self.permitted_now(&covered)?;
        if call.withdrawal.is_withdrawn() {
            return Err(Declined::Withdrawn.into());
        }
        let outcome = self
            .launcher
            .launch(&LaunchOrder {
                bound: &covered.bound,
                permissions,
                values: &values,
                withdrawal: call.withdrawal,
            })
            .map_err(|error| match error {
                LaunchError::Changed(file) => Changed::File(file).into(),
                LaunchError::NotStarted(source) => SecretError::NotStarted(source),
                LaunchError::Withdrawn => Declined::Withdrawn.into(),
            })?;
        let written = match permissions.output {
            Output::Private => Written::Private(outcome.output),
            Output::Returned => Written::Returned(Redactor::new(&values).strip(&outcome.output)),
        };
        Ok((outcome.ended, written))
    }

    /// What is permitted and what the values are, as of now. A rule counts as it is in force now. One
    /// that ended, or a value the person was not asked over, stops the run.
    fn permitted_now(&self, covered: &Covered) -> Result<(Permissions, RunValues), SecretError> {
        let key = covered.bound.key();
        let step = self.vault.step();
        let document = step.open()?.ok_or(Changed::Secret)?;
        let values = document
            .values_for(covered.bound.mappings())
            .map_err(|_| Changed::Secret)?;
        let permissions = match &covered.ground {
            Ground::Once {
                permissions,
                values: asked_over,
            } => (*asked_over == values)
                .then_some(*permissions)
                .ok_or(Changed::Secret)?,
            Ground::Saved => document
                .rules()
                .get(key)
                .map(Rule::permissions)
                .ok_or(Changed::Rule)?,
            Ground::Task(process) => self
                .tasks
                .of(process)
                .get(key)
                .map(Rule::permissions)
                .ok_or(Changed::Rule)?,
        };
        Ok((permissions, values))
    }

    /// Keeps private output under the key of now. A secret may have been set while the program ran, and
    /// what is sealed under the key before that opens no more.
    fn keep(&self, run: RunId, output: &ProgramOutput) -> Result<(), SecretError> {
        let step = self.vault.step();
        let document = step.open()?.ok_or(SecretError::UnknownOutput(run))?;
        self.outputs
            .keep(run, document.output_key(), output)
            .map_err(SecretError::Output)
    }

    /// Writes down that the use was refused, and gives back why, or that it could not be written down.
    fn refused(&self, book: &Book, used: JournaledUse, error: SecretError) -> SecretError {
        let written = error.why_not().map_or(Ok(()), |why| {
            self.journal
                .write(book, JournalEvent::Refused { used, why })
        });
        written.map_or_else(SecretError::Journal, |()| error)
    }

    /// Writes down that an approved or covered run ended without a start, and gives back why. That
    /// reason goes to the one who asked also when the line is not written: nothing follows from it.
    fn not_started(&self, book: &Book, used: JournaledUse, error: SecretError) -> SecretError {
        if let Some(why) = error.why_not() {
            let how = RunEnd::NotStarted(why);
            drop(self.journal.write(book, JournalEvent::Ended { used, how }));
        }
        error
    }
}

/// What a program wrote, as it may go on from here.
enum Written {
    Private(ProgramOutput),
    Returned(StrippedOutput),
}

#[cfg(test)]
mod tests;
