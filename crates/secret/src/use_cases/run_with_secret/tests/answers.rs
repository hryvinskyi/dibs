//! What the person is asked, and what comes of each answer.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use crate::fakes::*;
use crate::model::testing::{first, path};
use crate::ports::*;

use super::*;

#[test]
fn the_person_sees_the_use_with_every_argument_fixed_and_the_process_a_task_would_be() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Once));
    let request = deploy();
    let ran = host.run(&request).unwrap();

    let [seen] = host.approver.seen().try_into().unwrap();
    let exact = FakeBinder::new(machine.files.clone())
        .bind(&request.request, &request.request.exact_shape())
        .unwrap();
    assert_eq!(seen.bound, exact);
    assert_eq!(seen.reason, request.reason);
    assert_eq!(seen.task, Some(identity(AGENT, 1)));

    let used = JournaledUse::of(&exact, ran.run, request.item.clone());
    assert_eq!(
        machine.events(),
        [
            JournalEvent::Asked(used.clone()),
            JournalEvent::Approved {
                used: used.clone(),
                scope: Scope::Once
            },
            JournalEvent::Starting(used.clone()),
            JournalEvent::Ended {
                used,
                how: RunEnd::Program(Ended::Status(0))
            },
        ]
    );
}

#[test]
fn a_run_approved_once_is_asked_for_again() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Once));
    host.run(&deploy()).unwrap();
    host.run(&deploy()).unwrap();
    assert_eq!((host.windows(), host.started()), (2, 2));
    assert_eq!(host.keys(), []);
}

#[test]
fn a_choice_counts_only_after_an_authentication_that_names_it() {
    let machine = Machine::new();
    let strict = machine.host(allowing(Scope::Once));
    strict.run(&deploy()).unwrap();
    let task = machine.host(allowing(Scope::Task));
    task.run(&deploy()).unwrap();
    let loose = machine.host(loosening());
    machine
        .files
        .write_program("/work/two\u{202e}lines\n.sh", "#!/bin/bash\n");
    loose
        .run(&deploy_with(|parts| {
            parts.program = "./two\u{202e}lines\n.sh".to_owned();
            parts.mappings = crate::model::testing::mappings(&[("PASS", USED), ("TOKEN", UNUSED)]);
        }))
        .unwrap();

    assert_eq!(
        strict.authenticator.reasons(),
        ["use deploy-password once, in /work/deploy.sh"]
    );
    assert_eq!(
        task.authenticator.reasons(),
        ["use deploy-password for this task, in /work/deploy.sh"]
    );
    assert_eq!(
        loose.authenticator.reasons(),
        [
            "use api-token, deploy-password always, with any arguments after the first 1, \
             returning the output to the one who asks, with the values in the environment, \
             in /work/two⟨U+202E⟩lines⟨line feed⟩.sh"
        ]
    );
}

/// A person whose window ends so, or whose authentication does after they chose `scope`.
fn declining(at_window: bool, scope: Scope, declined: Declined) -> Person {
    if at_window {
        Person {
            approver: FakeApprover::declining(declined),
            ..allowing(scope)
        }
    } else {
        Person {
            authenticator: FakeAuthenticator::declining(declined),
            ..allowing(scope)
        }
    }
}

#[test]
fn nothing_runs_and_no_rule_is_kept_without_a_choice_and_an_authentication() {
    let cases = [
        (true, Scope::Always, Declined::Refused, WhyNot::Refused),
        (true, Scope::Always, Declined::TimedOut, WhyNot::TimedOut),
        (true, Scope::Always, Declined::Withdrawn, WhyNot::Withdrawn),
        (
            true,
            Scope::Always,
            Declined::Unavailable,
            WhyNot::PersonUnavailable,
        ),
        (false, Scope::Once, Declined::Refused, WhyNot::Refused),
        (false, Scope::Task, Declined::Refused, WhyNot::Refused),
        (false, Scope::Always, Declined::Refused, WhyNot::Refused),
    ];
    for (at_window, scope, declined, why) in cases {
        let machine = Machine::new();
        let host = machine.host(declining(at_window, scope, declined));
        let run = host.run(&deploy());
        assert!(
            matches!(run, Err(SecretError::Declined(answer)) if answer == declined),
            "{run:?}"
        );
        assert_eq!(host.authenticator.reasons().len(), usize::from(!at_window));
        assert_eq!((host.started(), host.keys()), (0, Vec::new()), "{scope:?}");
        assert_eq!(machine.kinds(), [JournalKind::Asked, JournalKind::Refused]);
        assert_eq!(machine.last_why(), Some(why));
    }
}

#[test]
fn an_answer_after_its_limit_starts_nothing() {
    for late_at_window in [true, false] {
        let machine = Machine::new();
        let (clock, again) = (machine.clock.clone(), machine.clock.clone());
        let late = time::Duration::minutes(6);
        let host = machine.host(if late_at_window {
            Person {
                approver: FakeApprover::new(move |_| {
                    clock.advance(late);
                    Ok(Approval {
                        scope: Scope::Always,
                        fixed: Fixed::All,
                        permissions: Permissions::default(),
                    })
                }),
                ..allowing(Scope::Always)
            }
        } else {
            Person {
                authenticator: FakeAuthenticator::new(move |_| {
                    again.advance(late);
                    Ok(())
                }),
                ..allowing(Scope::Always)
            }
        });
        let run = host.run(&deploy());
        assert!(
            matches!(run, Err(SecretError::Declined(Declined::TimedOut))),
            "{run:?}"
        );
        assert_eq!((host.started(), host.keys()), (0, Vec::new()));
        assert_eq!(machine.last_why(), Some(WhyNot::TimedOut));
    }
}

/// What the person fixed less of is the use they saw, not one that is read again: the argument they
/// freed is as free for this run as for the next ones.
#[test]
fn the_arguments_a_person_frees_are_free_in_the_rule_and_in_the_run() {
    let machine = Machine::new();
    let files = machine.files.clone();
    let host = machine.host(Person {
        // The second argument names a file only once the window is open.
        authenticator: FakeAuthenticator::new(move |_| {
            files.write("/work/blue", "put there meanwhile");
            Ok(())
        }),
        ..loosening()
    });
    host.run(&deploy()).unwrap();

    let [seen] = host.approver.seen().try_into().unwrap();
    let [started] = host.launcher.started().try_into().unwrap();
    assert_eq!(
        Ok(&started.bound),
        seen.bound.keeping_first(1.try_into().unwrap()).as_ref()
    );
    assert_eq!(started.permissions, LOOSE);
    let [rule] = host.rules().saved.try_into().unwrap();
    assert_eq!(rule.shape().fixed, first(1));
    assert_eq!(rule.key(), started.bound.key());
}

type IsExpected = fn(&SecretError) -> bool;

#[test]
fn a_request_that_comes_to_nothing_is_a_problem_and_asks_nobody() {
    let cases: [(&str, RunRequest, IsExpected); 2] = [
        (
            "a missing program",
            deploy_with(|parts| parts.program = "./missing.sh".to_owned()),
            |error| matches!(error, SecretError::CannotBind(BindProblem::Program { .. })),
        ),
        (
            "a secret nobody set",
            deploy_with(|parts| {
                parts.mappings =
                    crate::model::testing::mappings(&[("PASS", USED), ("ZONE", "missing")]);
            }),
            |error| matches!(error, SecretError::UnknownSecret(UnknownSecret(name)) if name.as_str() == "missing"),
        ),
    ];
    for (how, request, expected) in cases {
        let machine = Machine::new();
        let host = machine.host(allowing(Scope::Once));
        let error = host.run(&request).unwrap_err();
        assert!(expected(&error), "{how}: {error:?}");
        assert_eq!((host.windows(), host.started()), (0, 0), "{how}");
        assert_eq!(machine.kinds(), [], "{how}");
    }
}

#[test]
fn without_a_vault_there_is_no_secret() {
    let machine = Machine::without_vault();
    let host = machine.host(allowing(Scope::Once));
    let run = host.run(&deploy());
    assert!(
        matches!(&run, Err(SecretError::UnknownSecret(UnknownSecret(name))) if name.as_str() == USED),
        "{run:?}"
    );
    assert_eq!((host.windows(), machine.vault.written()), (0, 0));
}

#[test]
fn the_files_a_request_names_are_bound_by_the_rule_it_leads_to() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Always));
    let request = deploy_with(|parts| parts.bind = vec![path("/etc/tool.conf")]);
    host.run(&request).unwrap();
    let [rule] = host.rules().saved.try_into().unwrap();
    assert_eq!(rule.shape().bound, BTreeSet::from([path("/etc/tool.conf")]));
}

/// A window that gives a choice it did not offer.
struct Careless(Approval);

impl Approver for Careless {
    fn approve(
        &self,
        _ask: &ApprovalAsk<'_>,
        _limit: Duration,
        _withdrawal: &Withdrawal,
    ) -> Result<Approval, Declined> {
        Ok(self.0)
    }
}

/// Taken for the next best one, it would permit what nobody chose.
#[test]
fn a_choice_that_was_not_there_to_make_is_a_refusal() {
    let choice = |scope, fixed| Approval {
        scope,
        fixed,
        permissions: Permissions::default(),
    };
    for (how, approval) in [
        ("a task without a process", choice(Scope::Task, Fixed::All)),
        ("three of two arguments", choice(Scope::Always, first(3))),
    ] {
        let machine = Machine::new();
        let host = machine.host(allowing(Scope::Once));
        let mut deps = host.deps.clone();
        deps.approver = Arc::new(Careless(approval));
        let run = RunWithSecret::new(&deps).execute(&deploy(), None, &Withdrawal::default());
        assert!(
            matches!(run, Err(SecretError::Declined(Declined::Refused))),
            "{how}: {run:?}"
        );
        assert_eq!(host.authenticator.reasons(), [] as [String; 0], "{how}");
        assert_eq!((host.started(), host.keys()), (0, Vec::new()), "{how}");
    }
}
