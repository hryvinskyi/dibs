//! A person whose answers a test gives.
//!
//! Every fake here answers through a function of the test, which may do more than answer: move the
//! clock past the limit, withdraw the ask, change a file while the window is open. One who is gone
//! already is not answered, and the function is not called.

use std::fmt;
use std::sync::Mutex;
use std::time::Duration;

use super::locked;
use crate::model::{
    Approval, BoundUse, Declined, Fixed, Permissions, ProcessIdentity, ProgramOutput, Reason,
    RunId, Scope, SecretName, SecretValue,
};
use crate::ports::{
    ApprovalAsk, Approver, Authenticator, OutputWindow, SecretAsk, SecretEntry, WindowUnavailable,
    Withdrawal,
};

/// What the approval window was asked to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenAsk {
    /// The use.
    pub bound: BoundUse,
    /// The asker's reason.
    pub reason: Reason,
    /// The process a rule for the task would be tied to.
    pub task: Option<ProcessIdentity>,
}

type Choose = dyn Fn(&ApprovalAsk<'_>) -> Result<Approval, Declined> + Send + Sync;

/// An approval window. A choice the real one does not offer counts as a refusal: for a task without a
/// process to tie it to, or more arguments fixed than there are.
pub struct FakeApprover {
    choose: Box<Choose>,
    seen: Mutex<Vec<SeenAsk>>,
}

impl FakeApprover {
    /// A window the person answers with `choose`.
    pub fn new(
        choose: impl Fn(&ApprovalAsk<'_>) -> Result<Approval, Declined> + Send + Sync + 'static,
    ) -> Self {
        Self {
            choose: Box::new(choose),
            seen: Mutex::default(),
        }
    }

    /// A window the person lets everything through in for `scope`, its controls left as they start.
    pub fn allowing(scope: Scope) -> Self {
        Self::new(move |_| {
            Ok(Approval {
                scope,
                fixed: Fixed::All,
                permissions: Permissions::default(),
            })
        })
    }

    /// A window that ends in `declined` every time.
    pub fn declining(declined: Declined) -> Self {
        Self::new(move |_| Err(declined))
    }

    /// What was shown so far, oldest first.
    pub fn seen(&self) -> Vec<SeenAsk> {
        locked(&self.seen).clone()
    }
}

impl fmt::Debug for FakeApprover {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeApprover")
            .field("seen", &self.seen)
            .finish_non_exhaustive()
    }
}

impl Approver for FakeApprover {
    fn approve(
        &self,
        ask: &ApprovalAsk<'_>,
        _limit: Duration,
        withdrawal: &Withdrawal,
    ) -> Result<Approval, Declined> {
        if withdrawal.is_withdrawn() {
            return Err(Declined::Withdrawn);
        }
        locked(&self.seen).push(SeenAsk {
            bound: ask.bound.clone(),
            reason: ask.reason.clone(),
            task: ask.task.cloned(),
        });
        let approval = (self.choose)(ask)?;
        let offered = (approval.scope != Scope::Task || ask.task.is_some())
            && approval.fixed.divide(ask.bound.fixed_arguments()).is_ok();
        if offered {
            Ok(approval)
        } else {
            Err(Declined::Refused)
        }
    }
}

type Type = dyn Fn(&SecretAsk<'_>) -> Result<SecretValue, Declined> + Send + Sync;

/// A window a value is typed in.
pub struct FakeSecretEntry {
    answer: Box<Type>,
    seen: Mutex<Vec<(SecretName, bool)>>,
}

impl FakeSecretEntry {
    /// A window the person answers with `answer`.
    pub fn new(
        answer: impl Fn(&SecretAsk<'_>) -> Result<SecretValue, Declined> + Send + Sync + 'static,
    ) -> Self {
        Self {
            answer: Box::new(answer),
            seen: Mutex::default(),
        }
    }

    /// A window the person types `value` in, every time.
    pub fn typing(value: SecretValue) -> Self {
        Self::new(move |_| Ok(value.clone()))
    }

    /// Which secrets were asked for, and whether each was to be replaced, oldest first.
    pub fn seen(&self) -> Vec<(SecretName, bool)> {
        locked(&self.seen).clone()
    }
}

impl fmt::Debug for FakeSecretEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeSecretEntry")
            .field("seen", &self.seen)
            .finish_non_exhaustive()
    }
}

impl SecretEntry for FakeSecretEntry {
    fn enter(
        &self,
        ask: &SecretAsk<'_>,
        _limit: Duration,
        withdrawal: &Withdrawal,
    ) -> Result<SecretValue, Declined> {
        if withdrawal.is_withdrawn() {
            return Err(Declined::Withdrawn);
        }
        locked(&self.seen).push((ask.name.clone(), ask.replaces));
        (self.answer)(ask)
    }
}

type Confirm = dyn Fn(&str) -> Result<(), Declined> + Send + Sync;

/// The system's authentication.
pub struct FakeAuthenticator {
    answer: Box<Confirm>,
    reasons: Mutex<Vec<String>>,
}

impl FakeAuthenticator {
    /// An authentication the person answers with `answer`, given the sentence they read.
    pub fn new(answer: impl Fn(&str) -> Result<(), Declined> + Send + Sync + 'static) -> Self {
        Self {
            answer: Box::new(answer),
            reasons: Mutex::default(),
        }
    }

    /// One the person passes every time.
    pub fn confirming() -> Self {
        Self::new(|_| Ok(()))
    }

    /// One that ends in `declined` every time.
    pub fn declining(declined: Declined) -> Self {
        Self::new(move |_| Err(declined))
    }

    /// The sentences the person read, oldest first.
    pub fn reasons(&self) -> Vec<String> {
        locked(&self.reasons).clone()
    }
}

impl fmt::Debug for FakeAuthenticator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeAuthenticator")
            .field("reasons", &self.reasons)
            .finish_non_exhaustive()
    }
}

impl Authenticator for FakeAuthenticator {
    fn confirm(
        &self,
        reason: &str,
        _limit: Duration,
        withdrawal: &Withdrawal,
    ) -> Result<(), Declined> {
        if withdrawal.is_withdrawn() {
            return Err(Declined::Withdrawn);
        }
        locked(&self.reasons).push(reason.to_owned());
        (self.answer)(reason)
    }
}

/// A window for private output that remembers what it showed.
#[derive(Debug, Default)]
pub struct FakeOutputWindow {
    shown: Mutex<Vec<(RunId, ProgramOutput)>>,
}

impl FakeOutputWindow {
    /// What was shown, oldest first.
    pub fn shown(&self) -> Vec<(RunId, ProgramOutput)> {
        locked(&self.shown).clone()
    }
}

impl OutputWindow for FakeOutputWindow {
    fn show(&self, run: RunId, output: &ProgramOutput) -> Result<(), WindowUnavailable> {
        locked(&self.shown).push((run, output.clone()));
        Ok(())
    }
}
