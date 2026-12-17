//! Each kind of request and the use case that does it.

use yw_secret::model::ProcessId;
use yw_secret::ports::Withdrawal;
use yw_secret::use_cases::{
    Check, CheckUse, Dependencies, ListRules, ListSecrets, OpenOutput, Ran, RanOutput, ReadJournal,
    RevokeRule, RunWithSecret, SecretError, SecretStored, SetSecret, SummariseItem,
};
use yw_secret::wire::{
    Answer, CheckAnswer, ErrorCode, PROTOCOL, Request, RuleLine, RunAnswer, RunOutput,
    SummaryAnswer,
};

use super::answers::{cause, failed, is_fault, newest, problem};
use crate::Log;

/// The use cases of one host process, all over the same locks and rules.
pub(super) struct Requests {
    list_secrets: ListSecrets,
    set_secret: SetSecret,
    check_use: CheckUse,
    run_with_secret: RunWithSecret,
    list_rules: ListRules,
    revoke_rule: RevokeRule,
    read_journal: ReadJournal,
    summarise_item: SummariseItem,
    open_output: OpenOutput,
    log: Log,
}

impl Requests {
    pub(super) fn new(dependencies: &Dependencies, log: Log) -> Self {
        Self {
            list_secrets: ListSecrets::new(dependencies),
            set_secret: SetSecret::new(dependencies),
            check_use: CheckUse::new(dependencies),
            run_with_secret: RunWithSecret::new(dependencies),
            list_rules: ListRules::new(dependencies),
            revoke_rule: RevokeRule::new(dependencies),
            read_journal: ReadJournal::new(dependencies),
            summarise_item: SummariseItem::new(dependencies),
            open_output: OpenOutput::new(dependencies),
            log,
        }
    }

    /// Does what `request` asks for. It came from the process `caller`, when that is known, and is
    /// withdrawn when the one who asked is gone.
    pub(super) fn answer(
        &self,
        request: &Request,
        caller: Option<ProcessId>,
        withdrawal: &Withdrawal,
    ) -> Answer {
        let done = match request {
            Request::Hello { .. } => Ok(failed(
                ErrorCode::Malformed,
                &format!("version {PROTOCOL} of the protocol was agreed on already"),
            )),
            Request::List => self
                .list_secrets
                .execute()
                .map(|names| Answer::Secrets { names }),
            Request::Set { name } => self
                .set_secret
                .execute(name, withdrawal)
                .map(|stored| self.stored(&stored)),
            Request::Check(request) => Ok(Answer::Check(
                self.check_use
                    .execute(request, caller)
                    .map_or_else(|error| self.cannot_run(&error), checked),
            )),
            Request::Run(request) => self
                .run_with_secret
                .execute(request, caller, withdrawal)
                .map(|ran| self.ran(ran)),
            Request::Rules => self.list_rules.execute().map(|rules| {
                let saved = rules.saved.iter().map(RuleLine::saved);
                let for_task = rules.for_task.iter();
                let for_task = for_task.map(|(process, rule)| RuleLine::for_task(rule, *process));
                Answer::Rules {
                    rules: saved.chain(for_task).collect(),
                }
            }),
            Request::Revoke { key } => self.revoke_rule.execute(*key).map(|()| Answer::Revoked),
            Request::Log => self
                .read_journal
                .execute()
                .map(|reading| Answer::Log(newest(reading))),
            Request::Summary { item } => self.summarise_item.execute(item).map(|summary| {
                Answer::Summary(SummaryAnswer {
                    item: item.clone(),
                    summary: summary.summary,
                    chain: summary.chain,
                })
            }),
            Request::OpenOutput { run } => self
                .open_output
                .execute(*run, withdrawal)
                .map(|()| Answer::OutputShown),
        };
        done.unwrap_or_else(|error| {
            self.note(kind(request), &error);
            Answer::Failed(problem(&error))
        })
    }

    fn stored(&self, stored: &SecretStored) -> Answer {
        if let Some(error) = &stored.outputs_left {
            self.log.problem(
                "set: the private outputs of earlier runs are still there",
                error,
            );
        }
        Answer::Set {
            rules_ended: stored.rules_ended,
        }
    }

    fn cannot_run(&self, error: &SecretError) -> CheckAnswer {
        self.note("check", error);
        CheckAnswer::CannotRun(problem(error))
    }

    fn ran(&self, ran: Ran) -> Answer {
        if let Some(error) = &ran.unrecorded {
            self.log
                .problem("run: the end of a program is not in the journal", error);
        }
        let output = match ran.output {
            RanOutput::Returned(output) => RunOutput::Returned(output.into()),
            RanOutput::Kept => RunOutput::Private,
            RanOutput::NotKept(error) => {
                self.log.problem("run: private output is lost", &error);
                RunOutput::PrivateLost
            }
        };
        Answer::Run(RunAnswer {
            run: ran.run,
            ended: ran.ended,
            output,
        })
    }

    /// Writes `error` down when it is the host process's own.
    fn note(&self, kind: &str, error: &SecretError) {
        if is_fault(error) {
            match cause(error) {
                Some(cause) => self.log.note(&format!("{kind}: {error}: {cause}")),
                None => self.log.problem(kind, error),
            }
        }
    }
}

fn checked(check: Check) -> CheckAnswer {
    match check {
        Check::RunsUnasked { key } => CheckAnswer::RunsUnasked { key },
        Check::WouldAsk => CheckAnswer::WouldAsk,
    }
}

/// What a request is called in the log, with nothing of what is in it.
pub(super) fn kind(request: &Request) -> &'static str {
    match request {
        Request::Hello { .. } => "hello",
        Request::List => "list",
        Request::Set { .. } => "set",
        Request::Check(_) => "check",
        Request::Run(_) => "run",
        Request::Rules => "rules",
        Request::Revoke { .. } => "revoke",
        Request::Log => "log",
        Request::Summary { .. } => "summary",
        Request::OpenOutput { .. } => "open output",
    }
}
