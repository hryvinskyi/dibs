//! The text of an item the index keeps, and the text its vector is made from.

use yw_app::ports::IndexedText;

/// The most bytes of an item's notes the index keeps.
pub const NOTES_BUDGET: usize = 4096;

/// An item's indexed text: its title, its summary, and its notes, given newest first, joined by
/// line breaks and cut at the last whole character within [`NOTES_BUDGET`] bytes.
pub(crate) fn indexed_text<'a>(
    title: &str,
    summary: &str,
    notes: impl IntoIterator<Item = &'a str>,
) -> IndexedText {
    let mut joined = String::new();
    'notes: for note in notes {
        let separator = if joined.is_empty() { "" } else { "\n" };
        for c in separator.chars().chain(note.chars()) {
            if joined.len() + c.len_utf8() > NOTES_BUDGET {
                break 'notes;
            }
            joined.push(c);
        }
    }
    IndexedText {
        title: title.to_owned(),
        summary: summary.to_owned(),
        notes: joined,
    }
}

/// The text an item's vector is made from: its title, and its summary when it has one.
pub(crate) fn meaning_text(text: &IndexedText) -> String {
    if text.summary.is_empty() {
        text.title.clone()
    } else {
        format!("{}\n{}", text.title, text.summary)
    }
}
