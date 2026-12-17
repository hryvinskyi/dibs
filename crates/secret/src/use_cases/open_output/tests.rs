use crate::fakes::FakeAuthenticator;
use crate::model::*;
use crate::ports::Withdrawal;
use crate::use_cases::testing::*;
use crate::use_cases::*;

fn open(host: &Host, run: RunId) -> Result<(), SecretError> {
    OpenOutput::new(&host.deps).execute(run, &Withdrawal::default())
}

#[test]
fn an_output_is_shown_after_the_person_authenticated_and_the_line_was_written() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Once));
    let run = host.run(&deploy()).unwrap().run;

    open(&host, run).unwrap();
    assert_eq!(host.window.shown(), [(run, ProgramOutput::default())]);
    assert_eq!(
        host.authenticator.reasons()[1],
        format!("show the private output of the run {run}")
    );
    assert_eq!(
        machine.events().pop(),
        Some(JournalEvent::OutputOpened { run })
    );

    let refusing = machine.host(Person {
        authenticator: FakeAuthenticator::declining(Declined::Refused),
        ..allowing(Scope::Once)
    });
    let lines = machine.events().len();
    assert!(matches!(
        open(&refusing, run),
        Err(SecretError::Declined(Declined::Refused))
    ));
    assert_eq!(refusing.window.shown(), []);
    assert_eq!(machine.events().len(), lines);

    let unwritten = machine.host(allowing(Scope::Once));
    machine.journal.fail_at(JournalKind::OutputOpened);
    assert!(matches!(
        open(&unwritten, run),
        Err(SecretError::Journal(_))
    ));
    assert_eq!(unwritten.window.shown(), []);
}

#[test]
fn an_output_that_is_not_there_asks_nobody() {
    let unknown = RunId::from_bytes([9; 8]);
    for machine in [Machine::new(), Machine::without_vault()] {
        let host = machine.host(allowing(Scope::Once));
        let opened = open(&host, unknown);
        assert!(
            matches!(opened, Err(SecretError::UnknownOutput(run)) if run == unknown),
            "{opened:?}"
        );
        assert_eq!(host.authenticator.reasons(), [] as [String; 0]);
    }
}
