use super::*;

#[test]
fn an_item_created_before_a_creation_could_skip_the_similarity_check_reads_as_checked() {
    let stored = serde_json::json!({
        "kind": "item_created",
        "payload": {"item": 4, "external_ref": null, "title": "Rounding", "by": 1},
    });
    let EventKind::ItemCreated(created) = serde_json::from_value(stored).unwrap() else {
        panic!("not an item creation");
    };
    assert_eq!(created.similar_unchecked, None);
}
