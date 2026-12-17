mod answers;
mod covered;
mod endings;
mod races;
mod turns;

use crate::model::*;
use crate::use_cases::testing::*;
use crate::use_cases::*;

/// What a run that did not start because something changed answers.
fn changed(run: &Result<Ran, SecretError>) -> Option<&Changed> {
    match run {
        Err(SecretError::Changed(changed)) => Some(changed),
        _ => None,
    }
}

/// A journal line that says the program did not start.
fn not_started(machine: &Machine, why: WhyNot) {
    let last = machine.events().pop();
    assert!(
        matches!(
            last,
            Some(JournalEvent::Ended { how: RunEnd::NotStarted(written), .. }) if written == why
        ),
        "{last:?}"
    );
}
