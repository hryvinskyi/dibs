use crate::model::*;

#[test]
fn what_could_mislead_the_eye_is_shown_as_what_it_is() {
    let rows = [
        ("a line feed", "a\nb", "a⟨line feed⟩b"),
        ("a carriage return", "a\rb", "a⟨carriage return⟩b"),
        ("a tab", "a\tb", "a⟨tab⟩b"),
        ("another control character", "a\u{1b}[2Kb", "a⟨U+001B⟩[2Kb"),
        ("a control character past ASCII", "a\u{9b}b", "a⟨U+009B⟩b"),
        ("another line break", "a\u{2028}b", "a⟨U+2028⟩b"),
        ("an override of the direction", "a\u{202e}b", "a⟨U+202E⟩b"),
        ("an isolate of the direction", "a\u{2066}b", "a⟨U+2066⟩b"),
        ("a mark of the direction", "a\u{61c}b", "a⟨U+061C⟩b"),
        ("a joiner without width", "a\u{200d}b", "a⟨U+200D⟩b"),
        ("a byte order mark", "a\u{feff}b", "a⟨U+FEFF⟩b"),
        ("a letter that is blank", "a\u{3164}b", "a⟨U+3164⟩b"),
        ("a variation selector", "a\u{fe0f}b", "a⟨U+FE0F⟩b"),
        ("a tag", "a\u{e0041}b", "a⟨U+E0041⟩b"),
        ("another space", "a\u{a0}b", "a⟨U+00A0⟩b"),
        ("a wide space", "a\u{3000}b", "a⟨U+3000⟩b"),
        ("a symbol that is blank", "a\u{2800}b", "a⟨U+2800⟩b"),
        ("what stands for an object", "a\u{fffc}b", "a⟨U+FFFC⟩b"),
        ("a character of private use", "a\u{f85f}b", "a⟨U+F85F⟩b"),
        ("the last one of them", "a\u{10fffd}b", "a⟨U+10FFFD⟩b"),
        ("a run of spaces", "a  b   ", "a⟨2 spaces⟩b⟨3 spaces⟩"),
        (
            "a text that looks like one of these",
            "⟨tab⟩",
            "⟨U+27E8⟩tab⟨U+27E9⟩",
        ),
        (
            "nothing to escape beside a tab",
            "\t'naïve' \\n %20 \"$x\" 日本 é \u{fffd}",
            "⟨tab⟩'naïve' \\n %20 \"$x\" 日本 é \u{fffd}",
        ),
    ];
    for (what, text, safe) in rows {
        assert_eq!(shown(text), safe, "{what}");
    }
}

#[test]
fn lines_are_numbered_and_keep_their_indentation() {
    let script = format!(
        "#!/bin/sh\nif x; then\n\ty\n        z\n\n{}fi",
        "#\n".repeat(5)
    );
    let safe = [
        " 1  #!/bin/sh",
        " 2  if x; then",
        " 3      y",
        " 4          z",
        " 5  ",
        " 6  #",
        " 7  #",
        " 8  #",
        " 9  #",
        "10  #",
        "11  fi",
    ];
    assert_eq!(shown_lines(&script), safe.join("\n"));
    assert_eq!(shown_lines("one\n"), "1  one", "a last line that ends");
}

/// Enough of a blank between two pieces of a line puts the second out of sight.
#[test]
fn a_line_hides_nothing_far_to_the_right_or_behind_a_return() {
    let far = " ".repeat(300);
    let rows = [
        (format!("x=1{far}; rm y"), "1  x=1⟨300 spaces⟩; rm y"),
        (format!("{far}rm y"), "1  ⟨300 spaces⟩rm y"),
        ("x=1 \t\t\trm y".to_owned(), "1  x=1⟨13 spaces⟩rm y"),
        ("x=1        y".to_owned(), "1  x=1        y"),
        ("rm y\r# safe".to_owned(), "1  rm y⟨carriage return⟩# safe"),
        ("rm y\r\n".to_owned(), "1  rm y⟨carriage return⟩"),
        ("# safe\u{2028}".to_owned(), "1  # safe⟨U+2028⟩"),
    ];
    for (text, safe) in rows {
        assert_eq!(shown_lines(&text), safe, "{text:?}");
    }
}
