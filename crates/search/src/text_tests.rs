use crate::text::indexed_text;

#[test]
fn notes_fill_the_index_newest_first_cut_to_four_kibibytes_on_a_character_boundary() {
    let newest = "é".repeat(2000);
    let older = "ü".repeat(100);
    let oldest = "the oldest note";

    let text = indexed_text(
        "Export invoices",
        "Totals are wrong",
        [newest.as_str(), older.as_str(), oldest],
    );

    assert_eq!(text.title, "Export invoices");
    assert_eq!(text.summary, "Totals are wrong");
    assert!(text.notes.starts_with(&newest));
    assert_eq!(text.notes.len(), 4095);
    assert!(text.notes.ends_with('ü'));
    assert!(!text.notes.contains("oldest"));
}
