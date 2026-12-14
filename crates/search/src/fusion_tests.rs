use yw_app::ports::Vector;
use yw_domain::ids::ItemId;

use crate::fusion::{fuse, meaning_list};

fn vector(values: &[f32]) -> Vector {
    Vector::new(values.to_vec()).unwrap()
}

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-12
}

#[test]
fn an_items_score_is_one_over_sixty_plus_its_rank_summed_over_the_lists_it_is_in() {
    let text = [ItemId(1), ItemId(2), ItemId(3)];
    let meaning = [ItemId(4), ItemId(5), ItemId(3)];

    let fused = fuse(&[&text, &meaning]);

    let expected = [
        (ItemId(3), 2.0 / 63.0),
        (ItemId(1), 1.0 / 61.0),
        (ItemId(4), 1.0 / 61.0),
        (ItemId(2), 1.0 / 62.0),
        (ItemId(5), 1.0 / 62.0),
    ];
    assert_eq!(fused.len(), expected.len());
    for ((item, score), (want_item, want_score)) in fused.iter().zip(expected) {
        assert_eq!(*item, want_item);
        assert!(close(*score, want_score), "{item}: {score} != {want_score}");
    }
}

#[test]
fn a_meaning_hit_below_the_least_cosine_is_dropped_and_one_at_it_is_kept() {
    // The second item lies at 11 / 20 exactly, its length 20 (121 + 225 + 25 + 25 + 4 = 400).
    let query = vector(&[1.0, 0.0, 0.0, 0.0, 0.0]);
    let rows = vec![
        (ItemId(1), vector(&[11.0, 15.0, 5.0, 5.0, 2.01])),
        (ItemId(2), vector(&[11.0, 15.0, 5.0, 5.0, 2.0])),
        (ItemId(3), vector(&[2.0, 0.1, 0.0, 0.0, 0.0])),
        (ItemId(4), vector(&[0.0, 1.0, 0.0, 0.0, 0.0])),
    ];

    let ranked = meaning_list(&query, &rows);

    assert_eq!(ranked, vec![ItemId(3), ItemId(2)]);
}
