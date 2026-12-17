//! The order a text is drawn in.

/// What has every character after it drawn to the right of the one before it, whatever it is, up to
/// [`END`] or the end of the line.
const LEFT_TO_RIGHT: char = '\u{202d}';
const END: char = '\u{202c}';

/// `text` for the system to draw with the characters of each line in the order they have in it.
///
/// Left to itself, the system draws letters that are written from right to left in that direction, and
/// the numbers and the words between them too. Arguments then stand in another order than the program
/// gets them in. Such a word is harder to read here, but every character is where it counts.
///
/// `text` has been made safe to show, so neither of the two characters is in it and nothing in it can end
/// the order early. This is for what is drawn, and not for a text that somebody copies or a program reads:
/// the two characters cannot be seen.
pub(crate) fn in_order(text: &str) -> String {
    let lines = text.split('\n');
    let lines: Vec<_> = lines
        .map(|line| format!("{LEFT_TO_RIGHT}{line}{END}"))
        .collect();
    lines.join("\n")
}
