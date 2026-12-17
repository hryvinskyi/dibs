//! The processes of this machine, as its kernel has them.

#[cfg_attr(target_os = "macos", path = "processes/macos.rs")]
#[cfg_attr(not(target_os = "macos"), path = "processes/proc.rs")]
mod kernel;

use yw_secret::model::{AbsolutePath, ProcessId, ProcessIdentity};
use yw_secret::ports::Processes;

use kernel::Kernel;

/// The most processes that are asked on the way up from one. Programs do not nest this deep.
const HIGHEST: usize = 1000;

/// The processes that run now. One that ended counts as gone even while its parent has not asked for
/// its status.
///
/// The kernel of macOS tells nothing of the processes of another user, so there such a process on the
/// way up ends the way, and whatever is above it is not found to be an ancestor.
#[derive(Debug, Default)]
pub struct KernelProcesses {
    kernel: Kernel,
}

impl KernelProcesses {
    /// The processes of this machine.
    pub fn new() -> Self {
        Self::default()
    }
}

impl Processes for KernelProcesses {
    fn is_ancestor(&self, ancestor: ProcessId, process: ProcessId) -> bool {
        leads_up_to(ancestor, process, |process| {
            ProcessId::new(self.kernel.look(process)?.parent)
        })
    }

    fn identify(&self, process: ProcessId) -> Option<ProcessIdentity> {
        let started = self.kernel.look(process)?.started;
        let program = self
            .kernel
            .program(process)
            .and_then(|path| AbsolutePath::from_path(&path).ok());
        // Both are of one process only when the number did not go to another one between the two.
        (self.kernel.look(process)?.started == started).then_some(ProcessIdentity {
            id: process,
            started,
            program,
        })
    }
}

/// Whether `ancestor` is met on the way up from `process`, with `parent` saying who started one.
///
/// A process can end while the way is followed, and its number can go to a process of another family.
/// So once a process was asked for its parent, the one below it is asked again: while that one still
/// names it, its number was still its own.
fn leads_up_to(
    ancestor: ProcessId,
    process: ProcessId,
    parent: impl Fn(ProcessId) -> Option<ProcessId>,
) -> bool {
    let mut below = process;
    let mut above = parent(below);
    for _ in 0..HIGHEST {
        let Some(current) = above else {
            return false;
        };
        if current == ancestor {
            return true;
        }
        above = parent(current);
        if parent(below) != Some(current) {
            return false;
        }
        below = current;
    }
    false
}

#[cfg(test)]
mod tests;
