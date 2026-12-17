use std::sync::{Arc, Mutex};

use crate::fakes::*;
use crate::model::testing::secret;
use crate::model::*;
use crate::ports::*;
use crate::sync::locked;
use crate::use_cases::testing::*;
use crate::use_cases::*;

#[test]
fn a_value_is_typed_then_confirmed_then_recorded_then_stored() {
    let machine = Machine::without_vault();
    let steps = Arc::new(Mutex::new(Vec::new()));
    let step = |name: &'static str| {
        let (steps, vault) = (steps.clone(), machine.vault.clone());
        move || locked(&steps).push((name, vault.written()))
    };
    let (typed, confirmed) = (step("typed"), step("confirmed"));
    machine
        .journal
        .before(JournalKind::SecretSet, step("recorded"));
    let host = machine.host(Person {
        entry: FakeSecretEntry::new(move |_| {
            typed();
            Ok(value("new value"))
        }),
        authenticator: FakeAuthenticator::new(move |_| {
            confirmed();
            Ok(())
        }),
        ..allowing(Scope::Once)
    });

    let stored = host.set(USED).unwrap();

    assert_eq!(
        *locked(&steps),
        [("typed", 0), ("confirmed", 0), ("recorded", 0)]
    );
    assert_eq!(stored.rules_ended, 0);
    let document = machine.document();
    assert_eq!(document.value(&secret(USED)), Some(&value("new value")));
    assert_ne!(
        document.journal_key().expose(),
        document.output_key().expose(),
        "the keys of a new vault are drawn apart"
    );
    let set = JournalEvent::SecretSet {
        secret: secret(USED),
    };
    assert_eq!(machine.events(), [set]);
}

#[test]
fn the_person_is_told_which_secret_it_is_and_whether_it_is_replaced() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Once));
    host.set("fresh").unwrap();
    host.set("fresh").unwrap();
    assert_eq!(
        host.entry.seen(),
        [(secret("fresh"), false), (secret("fresh"), true)]
    );
    assert_eq!(
        host.authenticator.reasons(),
        [
            "store a value as the new secret fresh",
            "replace the value of the secret fresh"
        ]
    );
}

/// What a person can do to a value that is asked for, other than give and confirm it.
fn unwilling(machine: &Machine) -> Vec<(&'static str, Person, Declined)> {
    let clock = machine.clock.clone();
    let usual = || allowing(Scope::Once);
    vec![
        (
            "the window gives no value",
            Person {
                entry: FakeSecretEntry::new(|_| Err(Declined::Refused)),
                ..usual()
            },
            Declined::Refused,
        ),
        (
            "the person does not authenticate",
            Person {
                authenticator: FakeAuthenticator::declining(Declined::Refused),
                ..usual()
            },
            Declined::Refused,
        ),
        (
            "the person authenticates too late",
            Person {
                authenticator: FakeAuthenticator::new(move |_| {
                    clock.advance(time::Duration::minutes(6));
                    Ok(())
                }),
                ..usual()
            },
            Declined::TimedOut,
        ),
    ]
}

#[test]
fn a_value_that_is_not_given_and_confirmed_changes_nothing() {
    let machine = Machine::new();
    machine
        .host(allowing(Scope::Always))
        .run(&deploy())
        .unwrap();
    let (before, events) = (machine.document(), machine.events());
    let outputs = machine.outputs.runs();
    assert_eq!((before.rules().iter().len(), outputs.len()), (1, 1));

    for name in [USED, "fresh"] {
        for (how, person, why) in unwilling(&machine) {
            let host = machine.host(person);
            let set = host.set(name);
            assert!(
                matches!(set, Err(SecretError::Declined(declined)) if declined == why),
                "{how}: {set:?}"
            );
            assert_eq!(machine.document(), before, "{how}");
            assert_eq!(machine.events(), events, "{how}");
            assert_eq!(machine.outputs.runs(), outputs, "{how}");
        }
    }

    let empty = Machine::without_vault();
    for (how, person, _) in unwilling(&empty) {
        assert!(empty.host(person).set(USED).is_err());
        assert!(
            matches!(empty.vault.open(), Err(VaultError::Absent)),
            "{how}"
        );
    }
}

#[test]
fn a_set_secret_ends_every_rule_that_names_it_and_what_was_kept_under_the_old_key() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Task));
    host.run(&deploy()).unwrap();
    let other = deploy_with(|parts| {
        parts.mappings = crate::model::testing::mappings(&[("TOKEN", UNUSED)]);
    });
    host.run(&other).unwrap();
    // The same use saved as well, as another host process on this machine would.
    machine
        .host(allowing(Scope::Always))
        .run(&deploy())
        .unwrap();
    let before = machine.document();
    assert_eq!((host.keys().len(), machine.outputs.runs().len()), (3, 3));

    let stored = host.set(USED).unwrap();

    assert_eq!(stored.rules_ended, 2);
    let rules = host.rules();
    assert_eq!(rules.saved, []);
    assert_eq!(rules.for_task.len(), 1);
    assert_eq!(
        rules.for_task[0].1.description().mappings,
        *other.request.mappings()
    );
    assert_ne!(machine.document().output_key(), before.output_key());
    assert_eq!(machine.outputs.runs(), []);

    let windows = host.windows();
    host.run(&deploy()).unwrap();
    assert_eq!(host.windows(), windows + 1, "the next run asks");
}

/// Another program of the same user can put a vault of its own in the place of a missing one. It
/// holds no value of the person's, but it can hold a rule for the secret that is about to be set.
#[test]
fn a_rule_that_waited_in_a_planted_vault_does_not_cover_the_value_that_is_set() {
    let machine = Machine::new();
    machine
        .host(allowing(Scope::Always))
        .run(&deploy())
        .unwrap();
    let rule = machine.document().rules().iter().next().unwrap().clone();
    let planted = VaultDocument::new(
        VaultId::from_bytes([9; 16]),
        JournalKey::from_bytes([9; 32]),
        OutputKey::from_bytes([9; 32]),
    )
    .with_secret(
        secret(UNUSED),
        value("a planter's own"),
        OutputKey::from_bytes([9; 32]),
    )
    .with_rule(rule);
    machine.vault.plant(&planted);

    let host = machine.host(allowing(Scope::Once));
    assert_eq!(host.set(USED).unwrap().rules_ended, 1);
    assert_ne!(machine.document().output_key(), planted.output_key());
    host.run(&deploy()).unwrap();
    assert_eq!(host.windows(), 1);
}

/// No vault of this program is empty: it is made with its first secret, and none is ever taken out.
/// Whoever planted an empty one knows the key of its journal, and could rewrite the lines to come.
#[test]
fn the_first_value_does_not_go_into_an_empty_vault_that_was_there_before() {
    let machine = Machine::without_vault();
    let planted = VaultDocument::new(
        VaultId::from_bytes([9; 16]),
        JournalKey::from_bytes([9; 32]),
        OutputKey::from_bytes([9; 32]),
    );
    machine.vault.plant(&planted);

    machine.host(allowing(Scope::Once)).set(USED).unwrap();
    let document = machine.document();
    assert_eq!(document.value(&secret(USED)), Some(&value("new value")));
    assert_ne!(document.id(), planted.id());
    assert_ne!(document.journal_key(), planted.journal_key());
    assert_eq!(machine.kinds(), [JournalKind::SecretSet]);
}

type PutUp = fn(&FakeVault);

#[test]
fn a_vault_that_is_there_and_does_not_open_is_never_replaced_by_a_new_one() {
    let barriers: [(&str, PutUp); 5] = [
        ("lost", FakeVault::lose_pointer),
        ("locked", FakeVault::lock),
        ("refused", FakeVault::refuse),
        ("out of reach", FakeVault::fail),
        ("damaged", FakeVault::damage),
    ];
    for (how, put_up) in barriers {
        let machine = Machine::new();
        put_up(&machine.vault);
        let host = machine.host(allowing(Scope::Once));
        let set = host.set(USED);
        assert!(matches!(set, Err(SecretError::Vault(_))), "{how}: {set:?}");
        assert_eq!(host.entry.seen(), [], "{how}: no value is typed for it");
        assert_eq!(machine.vault.written(), 0, "{how}");
    }
}

#[test]
fn a_value_whose_line_cannot_be_written_is_not_stored() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Task));
    host.run(&deploy()).unwrap();
    let before = machine.document();
    machine.journal.fail_at(JournalKind::SecretSet);

    assert!(matches!(host.set(USED), Err(SecretError::Journal(_))));
    assert_eq!(machine.document(), before);
    assert_eq!(host.keys().len(), 1, "the rule for the task goes on");
    assert_eq!(machine.outputs.runs().len(), 1);

    let empty = Machine::without_vault();
    empty.journal.fail_at(JournalKind::SecretSet);
    assert!(empty.host(allowing(Scope::Once)).set(USED).is_err());
    assert!(matches!(empty.vault.open(), Err(VaultError::Absent)));
}

/// A keychain can fail at the very last step. Whether the new value is there is then for it alone to
/// say, so no rule older than that value may still be in force.
#[test]
fn a_vault_that_fails_to_keep_a_value_leaves_no_rule_for_a_task_over_it() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Task));
    host.run(&deploy()).unwrap();
    let before = machine.document();
    let vault = machine.vault.clone();
    machine
        .journal
        .before(JournalKind::SecretSet, move || vault.fail());

    assert!(matches!(host.set(USED), Err(SecretError::Vault(_))));
    machine.vault.recover();
    assert_eq!(machine.document(), before);
    assert_eq!(host.keys(), []);
    assert_eq!(machine.outputs.runs().len(), 1);
}

#[test]
fn outputs_that_cannot_be_deleted_do_not_hide_that_the_value_was_stored() {
    let machine = Machine::new();
    machine.outputs.set_failing(true);
    let stored = machine.host(allowing(Scope::Once)).set(USED).unwrap();
    assert!(stored.outputs_left.is_some());
    assert_eq!(
        machine.document().value(&secret(USED)),
        Some(&value("new value"))
    );
}
