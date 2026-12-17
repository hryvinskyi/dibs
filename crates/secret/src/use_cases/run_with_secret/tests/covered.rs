//! Which runs go unasked.

use crate::model::testing::path;

use super::*;

#[test]
fn a_rule_for_always_covers_later_runs_as_it_was_permitted_also_after_a_restart() {
    let machine = Machine::new();
    machine.host(loosening()).run(&deploy()).unwrap();
    let asked = machine.kinds();
    assert_eq!(
        asked,
        [
            JournalKind::Asked,
            JournalKind::Approved,
            JournalKind::RuleSaved,
            JournalKind::Starting,
            JournalKind::Ended
        ]
    );

    let host = machine.host(allowing(Scope::Once));
    host.run(&deploy_to("green")).unwrap();
    assert_eq!(host.windows(), 0);
    let [started] = host.launcher.started().try_into().unwrap();
    assert_eq!(started.permissions, LOOSE);
    assert_eq!(started.bound.free_arguments(), ["green"]);
    let [given] = started
        .values
        .iter()
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert_eq!(given.value, value(OLD_VALUE));
    assert_eq!(
        machine.kinds()[asked.len()..],
        [JournalKind::Starting, JournalKind::Ended]
    );

    machine.files.write("/work/first.conf", "changed");
    host.run(&deploy()).unwrap();
    assert_eq!(host.windows(), 1, "what the rule fixes has changed");
}

#[test]
fn a_rule_for_a_task_covers_the_asker_alone_and_ends_with_it() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Task));
    host.run(&deploy()).unwrap();
    host.run(&deploy()).unwrap();
    assert_eq!((host.windows(), host.started()), (1, 2));
    assert_eq!(machine.document().rules().iter().len(), 0);

    for asker in [None, Some(process(OTHER_AGENT))] {
        let windows = host.windows();
        // Another agent did not start the command line, so it is no process to tie a rule to, and
        // the choice of one is a refusal.
        let run = host.run(&deploy_with(|parts| parts.asker = asker));
        assert!(matches!(run, Err(SecretError::Declined(Declined::Refused))));
        assert_eq!(host.windows(), windows + 1, "{asker:?}");
        assert_eq!(host.approver.seen()[windows].task, None, "{asker:?}");
    }

    // The agent ends, and another one gets its number.
    machine.processes.end(process(AGENT));
    machine.processes.start(identity(AGENT, 9), None);
    machine
        .processes
        .start(identity(COMMAND_LINE, 10), Some(process(AGENT)));
    assert_eq!(host.keys(), []);
    let windows = host.windows();
    host.run(&deploy()).unwrap();
    assert_eq!(host.windows(), windows + 1);
}

#[test]
fn a_rule_for_a_task_ends_with_the_host_process() {
    let machine = Machine::new();
    machine.host(allowing(Scope::Task)).run(&deploy()).unwrap();
    let restarted = machine.host(allowing(Scope::Task));
    restarted.run(&deploy()).unwrap();
    assert_eq!(restarted.windows(), 1);
}

#[test]
fn a_rule_that_cannot_be_bound_any_more_does_not_cover_and_is_no_problem() {
    let machine = Machine::new();
    let binding = deploy_with(|parts| parts.bind = vec![path("/etc/tool.conf")]);
    let host = machine.host(allowing(Scope::Always));
    host.run(&binding).unwrap();
    host.run(&deploy()).unwrap();
    assert_eq!(host.windows(), 1, "a rule may bind more than is asked for");

    machine.files.remove("/etc/tool.conf");
    host.run(&deploy()).unwrap();
    assert_eq!(host.windows(), 2);
}

#[test]
fn a_rule_does_not_cover_a_request_that_names_a_file_it_does_not_bind() {
    let machine = Machine::new();
    let host = machine.host(allowing(Scope::Always));
    host.run(&deploy()).unwrap();
    host.run(&deploy_with(|parts| {
        parts.bind = vec![path("/etc/tool.conf")]
    }))
    .unwrap();
    assert_eq!(host.windows(), 2);
}
