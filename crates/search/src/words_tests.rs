use crate::text::shares_enough_words;

#[test]
fn by_words_alone_a_text_is_similar_when_it_holds_half_the_probes_distinct_words_of_three_letters_or_more()
 {
    let cases = [
        // Two of four words: exactly half.
        ("Fix invoice rounding totals", "Invoice totals drift", true),
        // Two of five words: "of" is too short to count.
        (
            "Fix the rounding of invoice totals",
            "Fix the login page",
            false,
        ),
        // Words are compared without case.
        ("Invoice Totals", "invoice totals drift", true),
        // A word said three times is one word of three.
        ("refund refund refund policy wording", "refund", false),
        // Only "fix" and "bug" count, and one of them is shared.
        ("Fix a bug in db", "fix the ui", true),
        // A probe with no word of three letters is similar to nothing, not even itself.
        ("Go to db", "Go to db", false),
    ];
    for (probe, text, similar) in cases {
        assert_eq!(
            shares_enough_words(probe, text),
            similar,
            "{probe:?} ~ {text:?}"
        );
    }
}
