//! The rules that last as long as a task.

use std::sync::{Arc, Mutex};

use crate::model::{Authority, OperationKey, ProcessId, ProcessIdentity, Rule, SecretName};
use crate::ports::Processes;
use crate::sync::locked;

/// The rules kept for a task, each under the process it is tied to. They are in memory alone, so they
/// end with the host process; and whenever they are looked at, those of a process that is gone are
/// dropped first.
pub(super) struct TaskRules {
    processes: Arc<dyn Processes>,
    kept: Mutex<Vec<(ProcessIdentity, Authority)>>,
}

impl TaskRules {
    pub(super) fn new(processes: Arc<dyn Processes>) -> Self {
        Self {
            processes,
            kept: Mutex::default(),
        }
    }

    /// The rules tied to `process`.
    pub(super) fn of(&self, process: &ProcessIdentity) -> Authority {
        self.look(|kept| {
            kept.iter()
                .find(|(tied, _)| tied.is_same_process(process))
                .map(|(_, rules)| rules.clone())
                .unwrap_or_default()
        })
    }

    /// Every rule, with the process it is tied to.
    pub(super) fn all(&self) -> Vec<(ProcessId, Rule)> {
        self.look(|kept| {
            kept.iter()
                .flat_map(|(process, rules)| rules.iter().map(|rule| (process.id, rule.clone())))
                .collect()
        })
    }

    /// Keeps `rule` until `process` ends.
    pub(super) fn keep(&self, process: &ProcessIdentity, rule: Rule) {
        self.look(|kept| {
            match kept
                .iter_mut()
                .find(|(tied, _)| tied.is_same_process(process))
            {
                Some((_, rules)) => *rules = std::mem::take(rules).with(rule),
                None => kept.push((process.clone(), Authority::default().with(rule))),
            }
        });
    }

    /// Ends the rules under `key`, of whatever process.
    pub(super) fn end(&self, key: OperationKey) {
        self.look(|kept| {
            for (_, rules) in kept {
                *rules = std::mem::take(rules).without(key);
            }
        });
    }

    /// Ends every rule that names `secret`, and says how many there were.
    pub(super) fn end_naming(&self, secret: &SecretName) -> usize {
        self.look(|kept| {
            let mut ended = 0;
            for (_, rules) in kept {
                ended += rules.naming(secret).count();
                *rules = std::mem::take(rules).without_secret(secret);
            }
            ended
        })
    }

    /// Looks at the rules of the processes that still run. A fault in the middle of a change leaves
    /// fewer rules, never more.
    fn look<T>(&self, at: impl FnOnce(&mut Vec<(ProcessIdentity, Authority)>) -> T) -> T {
        let mut kept = locked(&self.kept);
        kept.retain(|(process, rules)| rules.iter().len() > 0 && self.processes.is_alive(process));
        at(&mut kept)
    }
}
