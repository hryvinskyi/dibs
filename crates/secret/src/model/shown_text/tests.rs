use crate::model::*;

/// A row: the case, what was read, how long the file is, the text shown and how much is left out.
type Row = (&'static str, &'static [u8], u64, Option<&'static str>, u64);

#[test]
fn a_text_says_how_much_of_the_file_is_not_shown() {
    let rows: [Row; 6] = [
        ("read whole", b"echo \xc3\xa9", 7, Some("echo é"), 0),
        ("cut between two characters", b"echo", 7, Some("echo"), 3),
        ("cut inside a character", b"echo \xc3", 7, Some("echo "), 2),
        ("nothing read of it", b"", 7, Some(""), 7),
        ("not text", b"\xff\xfe\x00", 3, None, 3),
        (
            "a file that ends inside a character",
            b"echo \xc3",
            6,
            None,
            6,
        ),
    ];
    for (what, read, whole, text, left_out) in rows {
        let shown = ShownText::of(read, whole);
        assert_eq!(shown.text(), text, "{what}");
        assert_eq!(shown.left_out(), left_out, "{what}");
        assert_eq!(shown.whole(), whole, "{what}");
    }
}

#[test]
fn a_log_of_a_text_holds_none_of_it() {
    let shown = ShownText::of(b"curl example.com", 16);
    assert_eq!(format!("{shown:?}"), "ShownText(16 of 16 bytes)");
}
