//! What the system's authentication says the person confirms.

use crate::model::{Approval, BoundUse, Delivery, Fixed, Output, Scope, SecretName, shown};

/// The sentence for `approval` of `bound`: the secrets, how long it lasts, every choice that is not the
/// strict one, and the program last, since it alone can be long. A program that can click for the person
/// in the window cannot change what stands here.
pub(super) fn reason<'a>(
    bound: &BoundUse,
    secrets: impl IntoIterator<Item = &'a SecretName>,
    approval: &Approval,
) -> String {
    let secrets: Vec<_> = secrets.into_iter().map(SecretName::as_str).collect();
    let scope = match approval.scope {
        Scope::Once => "once",
        Scope::Task => "for this task",
        Scope::Always => "always",
    };
    let mut reason = format!("use {} {scope}", secrets.join(", "));
    if let Fixed::First(count) = approval.fixed {
        reason.push_str(&format!(", with any arguments after the first {count}"));
    }
    if approval.permissions.output == Output::Returned {
        reason.push_str(", returning the output to the one who asks");
    }
    if approval.permissions.delivery == Delivery::Environment {
        reason.push_str(", with the values in the environment");
    }
    reason.push_str(&format!(", in {}", bound.program().real_path));
    shown(&reason)
}
