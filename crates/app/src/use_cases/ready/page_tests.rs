use yw_domain::ids::ItemId;
use yw_domain::item::Rank;

use super::*;

/// Queue positions of one rank width, so they sort as their ids do.
fn at(id: u64) -> QueuePosition {
    QueuePosition {
        rank: Rank::parse(&format!("{id:03}1")).unwrap(),
        id: ItemId(id),
    }
}

/// Entries by id, each at its place in the queue.
type Placed = Vec<(QueuePosition, u64)>;

/// Ready items and left-out items, each by its id, in queue order.
fn queue(ready: &[u64], excluded: &[u64]) -> (Placed, Placed) {
    (
        ready.iter().map(|id| (at(*id), *id)).collect(),
        excluded.iter().map(|id| (at(*id), *id)).collect(),
    )
}

#[test]
fn a_page_holds_the_ready_items_after_its_cursor_and_the_left_out_ones_among_them() {
    type Expected = (Vec<u64>, Vec<u64>, Option<u64>);
    type Case = (
        &'static str,
        &'static [u64],
        &'static [u64],
        Option<u64>,
        usize,
        Expected,
    );
    let cases: Vec<Case> = vec![
        (
            "one more than the page holds",
            &[1, 2, 3],
            &[],
            None,
            2,
            (vec![1, 2], vec![], Some(2)),
        ),
        (
            "after the cursor, exactly as many as the page holds",
            &[1, 2, 3, 4],
            &[],
            Some(2),
            2,
            (vec![3, 4], vec![], None),
        ),
        (
            "left-out items go with the page whose ready items they sit among",
            &[1, 3, 5, 7],
            &[2, 4, 6, 8],
            None,
            2,
            (vec![1, 3], vec![2], Some(3)),
        ),
        (
            "the next page takes those after the cursor",
            &[1, 3, 5, 7],
            &[2, 4, 6, 8],
            Some(3),
            2,
            (vec![5, 7], vec![4, 6, 8], None),
        ),
        (
            "nothing after the cursor",
            &[1, 2],
            &[],
            Some(2),
            2,
            (vec![], vec![], None),
        ),
    ];
    for (case, ready, excluded, after, size, expected) in cases {
        let (ready, excluded) = queue(ready, excluded);
        let after = after.map(at);
        let (got_ready, got_excluded, next) = page_span(ready, excluded, after.as_ref(), size);
        assert_eq!(
            (
                got_ready,
                got_excluded,
                next.map(|position| position.id.get())
            ),
            expected,
            "{case}"
        );
    }
}
