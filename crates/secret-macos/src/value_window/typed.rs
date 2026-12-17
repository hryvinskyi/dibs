//! What the value window says, and whether what was typed is taken, apart from AppKit.

use yw_secret::model::SecretValue;
use yw_secret::ports::SecretAsk;

/// What the person reads before they type.
pub(super) fn explanation(ask: &SecretAsk<'_>) -> String {
    let replaced = if ask.replaces {
        "This replaces the value it has now. "
    } else {
        ""
    };
    format!(
        "{replaced}When it is stored, every rule that lets a program use this secret ends, and you \
         are asked again.\n\nTo paste, right-click a field."
    )
}

/// The value, when both fields hold the same one.
///
/// # Errors
/// The sentence that tells the person why it is not taken. It holds nothing of what was typed.
pub(super) fn typed(first: &str, second: &str) -> Result<SecretValue, String> {
    if first != second {
        return Err("The two values are not the same. Type it again, twice.".to_owned());
    }
    SecretValue::parse(first)
        .map_err(|why| format!("This is not taken: {why}. Type it again, twice."))
}

#[cfg(test)]
mod tests;
