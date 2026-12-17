use crate::model::*;
use crate::use_cases::testing::*;
use crate::use_cases::*;

#[test]
fn a_revoked_rule_ends_saved_or_for_a_task_and_the_next_run_asks() {
    for scope in [Scope::Always, Scope::Task] {
        let machine = Machine::new();
        let host = machine.host(allowing(scope));
        host.run(&deploy()).unwrap();
        let used = host.launcher.started()[0].bound.key();

        RevokeRule::new(&host.deps).execute(used).unwrap();
        assert_eq!(
            host.authenticator.reasons().len(),
            1,
            "to narrow asks nobody"
        );
        assert_eq!(
            machine.events().pop(),
            Some(JournalEvent::RuleRevoked {
                key: used,
                secrets: [crate::model::testing::secret(USED)].into(),
            }),
            "{scope:?}"
        );
        host.run(&deploy()).unwrap();
        assert_eq!(host.windows(), 2, "{scope:?}");
    }
}

/// One key can be under both: saved by a person while a rule for a task was there.
#[test]
fn a_rule_that_is_saved_and_for_a_task_ends_in_both_places() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Task));
    host.run(&deploy()).unwrap();
    machine
        .host(allowing(Scope::Always))
        .run(&deploy())
        .unwrap();
    let keys = host.keys();
    assert_eq!((keys.len(), keys[0]), (2, keys[1]));
    RevokeRule::new(&host.deps).execute(keys[0]).unwrap();
    assert_eq!(host.keys(), []);
}

#[test]
fn a_revocation_whose_line_cannot_be_written_is_not_done() {
    for scope in [Scope::Always, Scope::Task] {
        let machine = Machine::new();
        let host = machine.host(allowing(scope));
        host.run(&deploy()).unwrap();
        let keys = host.keys();
        machine.journal.fail_at(JournalKind::RuleRevoked);
        let revoked = RevokeRule::new(&host.deps).execute(keys[0]);
        assert!(matches!(revoked, Err(SecretError::Journal(_))));
        assert_eq!(host.keys(), keys, "{scope:?}");
    }
}

#[test]
fn a_key_without_a_rule_is_told_apart_from_one_that_ended() {
    let key = OperationKey::from_bytes([1; 32]);
    for machine in [Machine::new(), Machine::without_vault()] {
        let host = machine.host(allowing(Scope::Once));
        let revoked = RevokeRule::new(&host.deps).execute(key);
        assert!(
            matches!(revoked, Err(SecretError::UnknownRule(unknown)) if unknown == key),
            "{revoked:?}"
        );
    }
}
