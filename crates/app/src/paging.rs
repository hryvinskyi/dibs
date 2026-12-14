//! Pages of a long list: how many entries a page holds, and the cursor a page ends at.
//!
//! A cursor is opaque to whoever holds it: its text is written by yw and only read back by yw,
//! so a reader passes it on as it was given and never builds one.

use std::fmt;

use thiserror::Error;

use yw_domain::ids::{EventId, ItemId};
use yw_domain::item::Rank;

use crate::records::QueuePosition;

/// Why a page cannot be read as asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PagingError {
    /// The page would hold no entries, or more than a page may.
    #[error("a page holds 1 to 100 entries")]
    PageSize,
    /// The cursor is not one yw wrote.
    #[error("the cursor is not one this list gave; start from the first page")]
    Cursor,
}

/// How many entries a page holds: 1 to [`PageSize::MAX`], [`PageSize::DEFAULT`] unless asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageSize(usize);

impl PageSize {
    /// The entries a page holds when the reader does not say.
    pub const DEFAULT: usize = 20;
    /// The most entries a page holds.
    pub const MAX: usize = 100;

    /// A page of `entries` entries.
    ///
    /// # Errors
    /// [`PagingError::PageSize`] for none, or more than [`PageSize::MAX`].
    pub fn new(entries: usize) -> Result<Self, PagingError> {
        if (1..=Self::MAX).contains(&entries) {
            Ok(Self(entries))
        } else {
            Err(PagingError::PageSize)
        }
    }

    /// How many entries it holds.
    pub fn get(self) -> usize {
        self.0
    }
}

impl Default for PageSize {
    fn default() -> Self {
        Self(Self::DEFAULT)
    }
}

/// Which page to read: the first, or the one after a cursor an earlier page gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<C> {
    /// The cursor the page before ended at; `None` for the first page.
    pub after: Option<C>,
    /// How many entries the page holds.
    pub size: PageSize,
}

impl<C> Page<C> {
    /// The first page.
    pub fn first(size: PageSize) -> Self {
        Self { after: None, size }
    }

    /// The page after the one that ended at `cursor`.
    pub fn after(cursor: C, size: PageSize) -> Self {
        Self {
            after: Some(cursor),
            size,
        }
    }
}

/// Where a page of a list in queue order ended: the next page starts after this place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueCursor(QueuePosition);

impl QueueCursor {
    /// Reads a cursor from the text a page gave.
    ///
    /// # Errors
    /// [`PagingError::Cursor`] for any text no queue cursor was written as.
    pub fn parse(text: &str) -> Result<Self, PagingError> {
        let (rank, id) = text.split_once('.').ok_or(PagingError::Cursor)?;
        let rank = Rank::parse(rank).map_err(|_| PagingError::Cursor)?;
        let id = id.parse::<u64>().map_err(|_| PagingError::Cursor)?;
        Ok(Self(QueuePosition {
            rank,
            id: ItemId(id),
        }))
    }

    /// The place in the queue the page ended at.
    pub fn position(&self) -> &QueuePosition {
        &self.0
    }
}

impl From<QueuePosition> for QueueCursor {
    fn from(position: QueuePosition) -> Self {
        Self(position)
    }
}

impl fmt::Display for QueueCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0.rank.as_str(), self.0.id.get())
    }
}

/// Where a page of an item's history ended: the next page holds the events before this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryCursor(EventId);

impl HistoryCursor {
    /// Reads a cursor from the text a page gave.
    ///
    /// # Errors
    /// [`PagingError::Cursor`] for any text no history cursor was written as.
    pub fn parse(text: &str) -> Result<Self, PagingError> {
        text.parse::<u64>()
            .map(|id| Self(EventId(id)))
            .map_err(|_| PagingError::Cursor)
    }

    /// The oldest event the page held; the next page holds older ones.
    pub fn before(self) -> EventId {
        self.0
    }
}

impl From<EventId> for HistoryCursor {
    fn from(event: EventId) -> Self {
        Self(event)
    }
}

impl fmt::Display for HistoryCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.get())
    }
}

#[cfg(test)]
mod tests;
