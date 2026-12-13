//! An item's place in its project's queue.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::error::ItemError;

/// The digits of a rank, lowest first, in ASCII byte order: a rank's order is the byte order of
/// its text, which is how the store sorts it.
const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// The digit a rank never ends in: nothing fits between a rank and that rank followed by it.
const LOWEST: u8 = DIGITS[0];

/// An item's place in the queue: base-62 digits read as a fraction, so a key always fits
/// between two others and a move rewrites one item. Ordered as its bytes are, which is the
/// order of the fractions.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Rank(String);

impl Rank {
    /// Parses a rank: one or more base-62 digits that do not end in `0`.
    ///
    /// # Errors
    /// [`ItemError::Rank`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        let ok = text.bytes().all(|byte| DIGITS.contains(&byte))
            && text.bytes().last().is_some_and(|last| last != LOWEST);
        if ok {
            Ok(Self(text.to_owned()))
        } else {
            Err(ItemError::Rank)
        }
    }

    /// A rank strictly between `lower` and `upper`; no lower bound places it before every rank,
    /// no upper bound after every rank. The key grows by a digit only when its neighbours leave
    /// no room at the length they have.
    ///
    /// # Errors
    /// [`ItemError::RanksOutOfOrder`] when `lower` does not come before `upper`.
    pub fn between(lower: Option<&Self>, upper: Option<&Self>) -> Result<Self, ItemError> {
        if let (Some(lower), Some(upper)) = (lower, upper)
            && lower >= upper
        {
            return Err(ItemError::RanksOutOfOrder {
                lower: lower.0.clone(),
                upper: upper.0.clone(),
            });
        }
        let lower: Vec<usize> = lower.map(|rank| digits(&rank.0)).unwrap_or_default();
        let upper: Option<Vec<usize>> = upper.map(|rank| digits(&rank.0));
        let made = midpoint(&lower, upper.as_deref());
        Ok(Self(
            made.into_iter().map(|d| char::from(DIGITS[d])).collect(),
        ))
    }

    /// The digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Rank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for Rank {
    type Error = ItemError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Rank> for String {
    fn from(value: Rank) -> Self {
        value.0
    }
}

/// The value of each digit of a valid rank.
fn digits(text: &str) -> Vec<usize> {
    text.bytes()
        .filter_map(|byte| DIGITS.iter().position(|digit| *digit == byte))
        .collect()
}

/// The digits of a fraction strictly between `lower` (the fraction `0.lower`, an empty slice
/// being 0) and `upper` (`0.upper`, or 1 when there is none), given `lower < upper` and neither
/// ending in the lowest digit. The result does not end in the lowest digit either.
fn midpoint(lower: &[usize], upper: Option<&[usize]>) -> Vec<usize> {
    if let Some(upper) = upper {
        let shared = upper
            .iter()
            .enumerate()
            .take_while(|(at, digit)| lower.get(*at).copied().unwrap_or(0) == **digit)
            .count();
        if shared > 0 {
            let mut made = upper[..shared].to_vec();
            let rest_lower = lower.get(shared..).unwrap_or_default();
            made.extend(midpoint(rest_lower, Some(&upper[shared..])));
            return made;
        }
    }
    let low = lower.first().copied().unwrap_or(0);
    let high = upper.map_or(DIGITS.len(), |upper| upper.first().copied().unwrap_or(0));
    if high > low + 1 {
        return vec![(low + high).div_ceil(2)];
    }
    match upper {
        Some(upper) if upper.len() > 1 => vec![upper[0]],
        _ => {
            let mut made = vec![low];
            made.extend(midpoint(lower.get(1..).unwrap_or_default(), None));
            made
        }
    }
}
