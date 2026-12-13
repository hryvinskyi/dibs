//! Typed relations between two items.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::error::ItemError;
use crate::ids::{ItemId, MemberId};

/// How one item relates to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// The same work: the newer item is dropped into the older.
    Same,
    /// Work that follows from the other item.
    FollowUp,
    /// Related work beside the other item.
    Sibling,
    /// The same work in another repository.
    Twin,
    /// Found while working on the other item.
    FoundAt,
    /// Looks alike, and is not the same work.
    Differs,
}

impl LinkKind {
    /// Every kind, in a fixed order.
    pub const ALL: [Self; 6] = [
        Self::Same,
        Self::FollowUp,
        Self::Sibling,
        Self::Twin,
        Self::FoundAt,
        Self::Differs,
    ];

    /// The stable name (`same`, `follow_up`, …).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::FollowUp => "follow_up",
            Self::Sibling => "sibling",
            Self::Twin => "twin",
            Self::FoundAt => "found_at",
            Self::Differs => "differs",
        }
    }

    /// Parses a kind by its stable name.
    ///
    /// # Errors
    /// [`ItemError::LinkKind`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == text)
            .ok_or(ItemError::LinkKind)
    }

    /// Whether linking two items this way drops the newer one into the older.
    pub(super) const fn drops_newer(self) -> bool {
        match self {
            Self::Same => true,
            Self::FollowUp | Self::Sibling | Self::Twin | Self::FoundAt | Self::Differs => false,
        }
    }

    /// Whether answering it for a pair answers it for the pair the other way round.
    const fn is_symmetric(self) -> bool {
        match self {
            Self::Differs => true,
            Self::Same | Self::FollowUp | Self::Sibling | Self::Twin | Self::FoundAt => false,
        }
    }
}

impl fmt::Display for LinkKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A relation from one item to another, recorded by a member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The item it was recorded on.
    pub from: ItemId,
    /// The item it points to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
    /// The member who recorded it.
    pub by: MemberId,
    /// When.
    pub at: OffsetDateTime,
}

impl Link {
    /// Whether the link answers how `from` relates to `to`: a link from one to the other does,
    /// and a `differs` link answers the pair both ways.
    pub fn answers(&self, from: ItemId, to: ItemId) -> bool {
        (self.from, self.to) == (from, to)
            || (self.kind.is_symmetric() && (self.to, self.from) == (from, to))
    }
}
