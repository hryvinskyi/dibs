use crate::fakes::FakeVault;
use crate::model::*;
use crate::ports::{BindProblem, VaultError};
use crate::use_cases::testing::*;
use crate::use_cases::*;

fn check(host: &Host, request: &RunRequest) -> Result<Check, SecretError> {
    CheckUse::new(&host.deps).execute(&request.request, Some(process(COMMAND_LINE)))
}

#[test]
fn a_check_says_what_a_run_would_meet_and_leaves_no_trace() {
    let machine = Machine::new();
    for scope in [Scope::Always, Scope::Task] {
        let host = machine.host(allowing(scope));
        let request = deploy_to(&format!("{scope:?}"));
        host.run(&request).unwrap();
        let key = host.launcher.started()[0].bound.key();
        let before = (machine.document(), machine.events(), host.windows());

        assert_eq!(check(&host, &request).unwrap(), Check::RunsUnasked { key });
        assert_eq!(
            check(&host, &deploy_to("elsewhere")).unwrap(),
            Check::WouldAsk
        );

        let after = (machine.document(), machine.events(), host.windows());
        assert_eq!(after, before);
        assert_eq!((host.started(), host.authenticator.reasons().len()), (1, 1));
    }
}

type PutUp = fn(&FakeVault);
type IsExpected = fn(&SecretError) -> bool;

#[test]
fn a_check_says_why_a_use_cannot_run() {
    let cases: [(&str, PutUp, RunRequest, IsExpected); 3] = [
        (
            "a secret nobody set",
            |_| {},
            deploy_with(|parts| {
                parts.mappings = crate::model::testing::mappings(&[("PASS", "missing")]);
            }),
            |error| matches!(error, SecretError::UnknownSecret(_)),
        ),
        (
            "a missing program",
            |_| {},
            deploy_with(|parts| parts.program = "./missing.sh".to_owned()),
            |error| matches!(error, SecretError::CannotBind(BindProblem::Program { .. })),
        ),
        ("a locked vault", FakeVault::lock, deploy(), |error| {
            matches!(error, SecretError::Vault(VaultError::Locked))
        }),
    ];
    for (how, change, request, expected) in cases {
        let machine = Machine::new();
        change(&machine.vault);
        let error = check(&machine.host(allowing(Scope::Once)), &request).unwrap_err();
        assert!(expected(&error), "{how}: {error:?}");
    }
}
