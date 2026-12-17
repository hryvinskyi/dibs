//! How the parts of the window that can scroll share the room there is.

/// A part that scrolls when it gets less than it wants.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Part {
    /// The height at which all of it is seen, or as much of it as the window ever shows at once.
    pub(super) wanted: f64,
    /// The height under which nothing in it can be read.
    pub(super) least: f64,
}

/// The height of each of `parts` where they have `room` together. Those before the others are served
/// first. Each gets its least, or all it wants when that is less, also where there is no room for it.
pub(super) fn share(room: f64, parts: &[Part]) -> Vec<f64> {
    let least = |part: &Part| part.least.min(part.wanted);
    let mut spare = (room - parts.iter().map(least).sum::<f64>()).max(0.0);
    parts
        .iter()
        .map(|part| {
            let more = (part.wanted - least(part)).min(spare);
            spare -= more;
            least(part) + more
        })
        .collect()
}

#[cfg(test)]
mod tests;
