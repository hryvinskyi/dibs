//! Many requests at once: one thing at a time before the person, and one change at a time of the vault.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crate::fakes::*;
use crate::model::testing::secret;
use crate::ports::*;

use super::*;

/// A person who takes their time at the first authentication: it is `open` once the prompt is there,
/// and goes on when `answered`.
#[derive(Default)]
struct Slow {
    open: Signal,
    answered: Signal,
    once: AtomicBool,
}

impl Slow {
    fn person(self: &Arc<Self>, scope: Scope) -> Person {
        let slow = self.clone();
        Person {
            authenticator: FakeAuthenticator::new(move |_| {
                if !slow.once.swap(true, Ordering::SeqCst) {
                    slow.open.raise();
                    slow.answered.wait_for(1);
                }
                Ok(())
            }),
            ..allowing(scope)
        }
    }
}

fn last_arguments(host: &Host) -> Vec<String> {
    host.approver
        .seen()
        .iter()
        .map(|seen| seen.bound.fixed_arguments()[1].text().to_owned())
        .collect()
}

#[test]
fn five_wait_for_the_person_in_their_order_and_the_next_is_refused_as_busy() {
    let machine = Machine::new();
    let slow = Arc::new(Slow::default());
    let host = machine.host(slow.person(Scope::Once));
    thread::scope(|scope| {
        let mut runs = vec![scope.spawn(|| host.run(&deploy_to("0")))];
        slow.open.wait_for(1);
        for number in 1..=5 {
            let host = &host;
            runs.push(scope.spawn(move || host.run(&deploy_to(&number.to_string()))));
            host.deps.person.lined_up.wait_for(number);
        }

        let seventh = host.run(&deploy_to("6"));
        assert!(matches!(seventh, Err(SecretError::Busy)), "{seventh:?}");
        assert_eq!(machine.last_why(), Some(WhyNot::Busy));
        assert_eq!(
            last_arguments(&host),
            ["0"],
            "one window, until it is answered"
        );

        slow.answered.raise();
        for run in runs {
            run.join().unwrap().unwrap();
        }
    });
    assert_eq!(last_arguments(&host), ["0", "1", "2", "3", "4", "5"]);
    host.run(&deploy_to("7")).unwrap();
}

#[test]
fn a_waiting_caller_that_leaves_gives_its_place_up_and_is_never_shown() {
    let machine = Machine::new();
    let slow = Arc::new(Slow::default());
    let host = machine.host(slow.person(Scope::Once));
    let gone = Withdrawal::default();
    thread::scope(|scope| {
        let first = scope.spawn(|| host.run(&deploy_to("first")));
        slow.open.wait_for(1);
        let leaving = scope.spawn(|| host.run_until(&deploy_to("leaving"), &gone));
        host.deps.person.lined_up.wait_for(1);
        let staying = scope.spawn(|| host.run(&deploy_to("staying")));
        host.deps.person.lined_up.wait_for(2);

        gone.withdraw();
        let left = leaving.join().unwrap();
        assert!(
            matches!(left, Err(SecretError::Declined(Declined::Withdrawn))),
            "{left:?}"
        );
        assert_eq!(machine.last_why(), Some(WhyNot::Withdrawn));

        slow.answered.raise();
        first.join().unwrap().unwrap();
        staying.join().unwrap().unwrap();
    });
    assert_eq!(last_arguments(&host), ["first", "staying"]);
}

#[test]
fn a_run_that_waited_is_not_asked_for_when_a_rule_covers_it_by_then() {
    let machine = Machine::new();
    let slow = Arc::new(Slow::default());
    let host = machine.host(slow.person(Scope::Always));
    thread::scope(|scope| {
        let first = scope.spawn(|| host.run(&deploy()));
        slow.open.wait_for(1);
        let second = scope.spawn(|| host.run(&deploy()));
        host.deps.person.lined_up.wait_for(1);
        slow.answered.raise();
        first.join().unwrap().unwrap();
        second.join().unwrap().unwrap();
    });
    assert_eq!((host.windows(), host.started()), (1, 2));
}

/// A person who expects one prompt would confirm the other.
#[test]
fn a_value_and_an_opened_output_wait_for_the_window_of_a_run() {
    let machine = Machine::new();
    let earlier = machine.host(allowing(Scope::Once)).run(&deploy()).unwrap();
    let slow = Arc::new(Slow::default());
    let host = machine.host(slow.person(Scope::Once));
    let open = OpenOutput::new(&host.deps);
    thread::scope(|scope| {
        let run = scope.spawn(|| host.run(&deploy()));
        slow.open.wait_for(1);
        let opened = scope.spawn(|| open.execute(earlier.run, &Withdrawal::default()));
        host.deps.person.lined_up.wait_for(1);
        let set = scope.spawn(|| host.set(UNUSED));
        host.deps.person.lined_up.wait_for(2);

        assert_eq!(host.authenticator.reasons().len(), 1);
        assert_eq!(host.entry.seen(), []);
        slow.answered.raise();
        run.join().unwrap().unwrap();
        opened.join().unwrap().unwrap();
        set.join().unwrap().unwrap();
    });
    assert_eq!(host.authenticator.reasons().len(), 3);
}

#[test]
fn a_rule_approved_while_a_secret_is_being_set_is_there_beside_it() {
    let machine = Machine::new();
    let slow = Arc::new(Slow::default());
    let host = machine.host(slow.person(Scope::Always));
    thread::scope(|scope| {
        let set = scope.spawn(|| host.set(UNUSED));
        slow.open.wait_for(1);
        let run = scope.spawn(|| host.run(&deploy()));
        host.deps.person.lined_up.wait_for(1);
        slow.answered.raise();
        set.join().unwrap().unwrap();
        run.join().unwrap().unwrap();
    });
    let document = machine.document();
    assert_eq!(document.value(&secret(UNUSED)), Some(&value("new value")));
    assert_eq!(document.rules().iter().len(), 1);
}

/// Ending a rule asks nobody, so it can come between any two steps of the others. Each change of the
/// vault starts from the document the one before it left.
#[test]
fn a_rule_revoked_in_the_middle_of_another_change_stays_revoked_and_the_change_stays() {
    type Change = fn(&Host);
    let changes: [(JournalKind, Change, usize); 3] = [
        (
            JournalKind::SecretSet,
            |host| {
                host.set(UNUSED).unwrap();
            },
            1,
        ),
        (
            JournalKind::RuleSaved,
            |host| {
                host.run(&deploy_to("new")).unwrap();
            },
            2,
        ),
        (
            JournalKind::RuleRevoked,
            |host| {
                let key = host.keys()[0];
                RevokeRule::new(&host.deps).execute(key).unwrap();
            },
            0,
        ),
    ];
    for (line, change, left) in changes {
        let machine = Machine::new();
        let host = machine.host(allowing(Scope::Always));
        host.run(&deploy_to("one")).unwrap();
        host.run(&deploy_to("two")).unwrap();
        let revoked = host.keys()[1];
        let before = machine.vault.written();

        let (send, revoking) = std::sync::mpsc::channel();
        let (deps, revoke) = (host.deps.clone(), RevokeRule::new(&host.deps));
        machine.journal.before(line, move || {
            send.send(thread::spawn(move || revoke.execute(revoked)))
                .unwrap();
            deps.vault.lined_up.wait_for(1);
        });
        change(&host);
        revoking.recv().unwrap().join().unwrap().unwrap();

        assert_eq!(machine.vault.written(), before + 2, "{line:?}");
        let keys = host.keys();
        assert!(!keys.contains(&revoked), "{line:?}");
        assert_eq!(keys.len(), left, "{line:?}");
        if line == JournalKind::SecretSet {
            let document = machine.document();
            assert_eq!(document.value(&secret(UNUSED)), Some(&value("new value")));
        }
    }
}

/// A fault in one request must not keep the next ones from the person or from the vault.
#[test]
fn a_request_that_dies_on_the_way_leaves_the_others_their_turn() {
    let machine = Machine::new();
    let dying = AtomicBool::new(true);
    let host = machine.host(Person {
        approver: FakeApprover::new(move |_| {
            assert!(!dying.swap(false, Ordering::SeqCst), "the window died");
            Ok(Approval {
                scope: Scope::Always,
                fixed: Fixed::All,
                permissions: Permissions::default(),
            })
        }),
        ..allowing(Scope::Always)
    });
    machine
        .journal
        .before(JournalKind::RuleSaved, || panic!("the vault's step died"));
    thread::scope(|scope| {
        let window = scope.spawn(|| host.run(&deploy())).join();
        assert!(window.is_err());
        let step = scope.spawn(|| host.run(&deploy())).join();
        assert!(step.is_err());
    });
    assert_eq!((host.started(), host.keys()), (0, Vec::new()));

    host.run(&deploy()).unwrap();
    assert_eq!((host.started(), host.keys().len()), (1, 1));
}
