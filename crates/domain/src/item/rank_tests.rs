//! An item's place in the queue: a key that always fits between two neighbours.

use crate::item::{ItemError, Rank};

fn rank(text: &str) -> Rank {
    Rank::parse(text).unwrap()
}

fn assert_between(lower: Option<&Rank>, upper: Option<&Rank>) -> Rank {
    let made = Rank::between(lower, upper).unwrap();
    if let Some(lower) = lower {
        assert!(lower < &made, "{lower} < {made}");
    }
    if let Some(upper) = upper {
        assert!(&made < upper, "{made} < {upper}");
    }
    made
}

#[test]
fn a_rank_is_base_62_digits_that_do_not_end_in_the_lowest_digit() {
    let cases: &[(&str, bool)] = &[
        ("V", true),
        ("09AZaz", true),
        ("a0", false),
        ("", false),
        ("a-b", false),
        ("é", false),
    ];
    for (text, ok) in cases {
        assert_eq!(Rank::parse(text).is_ok(), *ok, "{text:?}");
    }
    assert_eq!(Rank::parse("a0").unwrap_err().code(), "invalid_rank");
}

#[test]
fn a_new_rank_falls_strictly_between_its_neighbours() {
    let rows: &[(Option<&str>, Option<&str>)] = &[
        (None, None),
        (None, Some("1")),
        (None, Some("01")),
        (Some("z"), None),
        (Some("zzz"), None),
        (Some("a"), Some("c")),
        (Some("a"), Some("b")),
        (Some("a"), Some("a1")),
        (Some("az"), Some("b")),
        (Some("Z"), Some("a")),
        (Some("9"), Some("A")),
    ];
    for (lower, upper) in rows {
        let lower = lower.map(rank);
        let upper = upper.map(rank);
        let made = assert_between(lower.as_ref(), upper.as_ref());
        assert_eq!(Rank::parse(made.as_str()).unwrap(), made, "{made} parses");
    }
}

#[test]
fn neighbours_out_of_order_or_equal_are_refused() {
    for (lower, upper) in [("b", "a"), ("a", "a")] {
        let error = Rank::between(Some(&rank(lower)), Some(&rank(upper))).unwrap_err();
        assert_eq!(error.code(), "ranks_out_of_order", "{lower} {upper}");
        assert!(matches!(error, ItemError::RanksOutOfOrder { .. }));
    }
}

/// A small seeded generator, so a failing sequence can be replayed.
struct XorShift(u64);

impl XorShift {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % bound as u64).unwrap()
    }
}

#[test]
fn ranks_made_between_random_neighbours_always_fit_and_sort_as_bytes_sort() {
    for seed in [1_u64, 42, 2_026, 0x5eed] {
        let mut random = XorShift(seed);
        let mut queue: Vec<Rank> = Vec::new();
        for _ in 0..1_500 {
            let at = random.below(queue.len() + 1);
            let lower = at.checked_sub(1).map(|i| &queue[i]);
            let upper = queue.get(at);
            let made = assert_between(lower, upper);
            queue.insert(at, made);
        }
        let mut by_ord = queue.clone();
        by_ord.sort();
        assert_eq!(by_ord, queue, "seed {seed}: the queue stays in rank order");
        let mut by_bytes = queue.clone();
        by_bytes.sort_by(|a, b| a.as_str().as_bytes().cmp(b.as_str().as_bytes()));
        assert_eq!(by_bytes, queue, "seed {seed}: byte order is rank order");
    }
}

#[test]
fn moving_items_to_the_front_or_back_again_and_again_keeps_finding_room() {
    let mut first = rank("V");
    let mut last = rank("V");
    for _ in 0..500 {
        first = assert_between(None, Some(&first));
        last = assert_between(Some(&last), None);
    }
    assert!(first.as_str().len() < 120, "{}", first.as_str().len());
    assert!(last.as_str().len() < 120, "{}", last.as_str().len());
}
