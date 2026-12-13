use yw_domain::ids::{EventId, ItemId};
use yw_domain::item::Rank;

use super::*;
use crate::records::QueuePosition;

#[test]
fn a_page_holds_one_to_a_hundred_entries_and_twenty_unless_asked() {
    for (asked, valid) in [(0, false), (1, true), (100, true), (101, false)] {
        assert_eq!(PageSize::new(asked).is_ok(), valid, "{asked}");
    }
    assert_eq!(PageSize::default().get(), 20);
}

#[test]
fn a_queue_cursor_reads_back_the_position_it_was_written_from() {
    let position = QueuePosition {
        rank: Rank::parse("Vz1").unwrap(),
        id: ItemId(42),
    };
    let cursor = QueueCursor::from(position.clone());
    let read = QueueCursor::parse(&cursor.to_string()).unwrap();
    assert_eq!(read.position(), &position);
}

#[test]
fn a_text_no_queue_cursor_was_written_as_is_refused() {
    for text in ["", "Vz1", "Vz1.", ".42", "Vz0.42", "Vz1.x", "Vz1.42.7"] {
        assert_eq!(
            QueueCursor::parse(text),
            Err(PagingError::Cursor),
            "{text:?}"
        );
    }
}

#[test]
fn a_history_cursor_reads_back_the_event_it_was_written_from() {
    let cursor = HistoryCursor::from(EventId(9_001));
    let read = HistoryCursor::parse(&cursor.to_string()).unwrap();
    assert_eq!(read.before(), EventId(9_001));
    for text in ["", "x", "-1", "1.2"] {
        assert_eq!(
            HistoryCursor::parse(text),
            Err(PagingError::Cursor),
            "{text:?}"
        );
    }
}
