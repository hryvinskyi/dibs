use std::sync::Arc;

use crate::fakes::FakeBinder;
use crate::model::Scope;
use crate::use_cases::Dependencies;
use crate::use_cases::testing::*;

use super::*;

/// Processes among which the agent ends as soon as it was found to be the caller's ancestor, and
/// another process gets its number.
struct Hasty(Machine);

impl Processes for Hasty {
    fn is_ancestor(&self, ancestor: ProcessId, process: ProcessId) -> bool {
        let processes = &self.0.processes;
        let answer = processes.is_ancestor(ancestor, process);
        processes.end(ancestor);
        processes.start(identity(ancestor.get(), 9), None);
        answer
    }

    fn identify(&self, process: ProcessId) -> Option<ProcessIdentity> {
        self.0.processes.identify(process)
    }
}

/// A rule tied to the later process would go on after the task ended.
#[test]
fn a_task_is_the_process_that_started_the_caller_and_not_a_later_one_with_its_number() {
    let machine = Machine::new();
    let deps: Dependencies = machine.host(allowing(Scope::Task)).deps;
    let covering = Covering::new(
        deps.vault.clone(),
        deps.tasks.clone(),
        Arc::new(FakeBinder::new(machine.files.clone())),
        Arc::new(Hasty(machine)),
    );
    let asker = covering.asker(&deploy().request, Some(process(COMMAND_LINE)));
    assert_eq!(asker, Some(identity(AGENT, 1)));
}
