use super::*;

#[test]
fn a_key_is_one_to_two_hundred_characters_of_one_line_with_nothing_around_it() {
    let longest = "k".repeat(SourceKey::LONGEST);
    for (text, valid) in [
        ("row-17", true),
        (longest.as_str(), true),
        (&"k".repeat(SourceKey::LONGEST + 1), false),
        ("", false),
        (" row-17", false),
        ("row\n17", false),
    ] {
        assert_eq!(SourceKey::parse(text).is_ok(), valid, "{text:?}");
    }
}
