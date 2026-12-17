use crate::model::*;
use crate::use_cases::testing::*;

#[test]
fn saved_rules_and_those_of_running_tasks_are_listed_apart() {
    let machine = Machine::without_vault();
    let host = machine.host(allowing(Scope::Task));
    let none = host.rules();
    assert_eq!((none.saved, none.for_task), (Vec::new(), Vec::new()));

    machine.vault.plant(&two_secrets(OLD_VALUE));
    machine.host(loosening()).run(&deploy()).unwrap();
    let for_task = deploy_with(|parts| parts.arguments = vec!["second".to_owned()]);
    host.run(&for_task).unwrap();

    let rules = host.rules();
    let [saved] = rules.saved.try_into().unwrap();
    assert_eq!(saved.permissions(), LOOSE);
    let [(agent, rule)] = rules.for_task.try_into().unwrap();
    assert_eq!(agent, process(AGENT));
    assert_eq!(rule.description().arguments, ["second"]);

    machine.processes.end(process(AGENT));
    let rules = host.rules();
    assert_eq!((rules.saved.len(), rules.for_task.len()), (1, 0));
}
