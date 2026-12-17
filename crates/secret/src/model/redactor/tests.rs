use zeroize::Zeroizing;

use crate::base64;
use crate::model::testing::secret;
use crate::model::*;

/// A redactor for these secrets, each a name and its value.
fn redactor(secrets: &[(&str, &str)]) -> Redactor {
    let values = secrets
        .iter()
        .enumerate()
        .map(|(number, (name, value))| RunValue {
            variable: VariableName::parse(&format!("V{number}")).unwrap(),
            secret: secret(name),
            value: SecretValue::parse(value).unwrap(),
        })
        .collect();
    Redactor::new(&RunValues::new(values))
}

fn stream(bytes: &[u8], end: StreamEnd) -> CapturedStream {
    CapturedStream {
        bytes: Zeroizing::new(bytes.to_vec()),
        end,
    }
}

/// What is left of `text` on standard output.
fn strip_stream(secrets: &[(&str, &str)], text: &[u8], end: StreamEnd) -> StrippedStream {
    let output = ProgramOutput {
        stdout: stream(text, end),
        stderr: CapturedStream::default(),
    };
    redactor(secrets).strip(&output).stdout
}

/// The same, of a whole text that is UTF-8 and stays so.
fn strip(secrets: &[(&str, &str)], text: &str) -> String {
    let left = strip_stream(secrets, text.as_bytes(), StreamEnd::Whole);
    assert_eq!(left.end(), StreamEnd::Whole, "{text}");
    String::from_utf8(left.into_bytes()).unwrap()
}

/// With letters, both digits that differ between the alphabets of base64, reserved characters, a `%`
/// and a character of two bytes.
const VALUE: &str = "pa/ss? 1%é~";

/// The spellings of [`VALUE`] that stand for nothing but it.
const SPELLINGS: [(&str, &str); 14] = [
    ("as it is", VALUE),
    ("hexadecimal", "70612f73733f203125c3a97e"),
    ("hexadecimal in capitals", "70612F73733F203125C3A97E"),
    ("hexadecimal over two lines", "70612f73733f2\r\n03125c3a97e"),
    (
        "hexadecimal with a digit to a line",
        "7\r\n0\r\n6\r\n1\r\n2\r\nf\r\n7\r\n3\r\n7\r\n3\r\n3\r\nf\r\n2\r\n0\r\n3\r\n1\r\n2\r\n5\r\nc\r\n3\r\na\r\n9\r\n7\r\ne",
    ),
    ("base64", "cGEvc3M/IDElw6l+"),
    ("base64 for addresses", "cGEvc3M_IDElw6l-"),
    ("base64 over lines of four", "cGEv\nc3M/\nIDEl\nw6l+"),
    ("reserved bytes encoded", "pa%2Fss%3F%201%25%C3%A9~"),
    (
        "every byte encoded, in small digits",
        "%70%61%2f%73%73%3f%20%31%25%c3%a9%7e",
    ),
    ("a form field", "pa%2Fss%3F+1%25%C3%A9%7E"),
    ("only some reserved bytes encoded", "pa/ss?%201%25é~"),
    ("the percent sign left alone", "pa%2Fss%3F%201%%C3%A9~"),
    ("digits of both cases", "pa%2fss%3F%201%25%C3%a9~"),
];

#[test]
fn a_value_is_replaced_in_every_spelling() {
    for (what, spelling) in SPELLINGS {
        let text = format!("token=.{spelling}. done");
        let left = strip(&[("api-token", VALUE)], &text);
        assert_eq!(left, "token=.[secret api-token]. done", "{what}");
    }
}

/// `%25` can be a percent sign encoded or three characters of the value itself.
#[test]
fn a_value_that_looks_percent_encoded_is_found_both_ways() {
    for text in ["a%25b", "a%2525b", "%61%25%32%35%62"] {
        assert_eq!(strip(&[("x", "a%25b")], text), "[secret x]", "{text}");
    }
}

#[test]
fn output_that_is_not_text_is_stripped_and_kept_as_it_is() {
    let left = strip_stream(
        &[("x", "made-up")],
        b"\xff\x00made-up\xfe\n",
        StreamEnd::Whole,
    );
    assert_eq!(left.bytes(), b"\xff\x00[secret x]\xfe\n");
}

/// The characters of base64 at either end of a value hold bits of its neighbours as well. They go with
/// it, and the neighbours' own characters stay.
#[test]
fn a_value_inside_longer_base64_goes_with_the_characters_it_shares() {
    let rows = [
        ("at the start of a group", "bWFkZS11cGNk", "[secret x]Nk"),
        ("one byte into it", "YW1hZGUtdXBjZA==", "Y[secret x]jZA=="),
        ("two bytes into it", "YWJtYWRlLXVwY2Q=", "YW[secret x]Y2Q="),
        ("two padded", "bWFkZS11cA==", "[secret x]"),
        ("one padded", "YW1hZGUtdXA=", "Y[secret x]"),
        ("its padding left out", "bWFkZS11cA", "[secret x]"),
        (
            "its padding on the next line",
            "bWFkZS11cA=\n= .",
            "[secret x] .",
        ),
    ];
    for (what, text, left) in rows {
        assert_eq!(strip(&[("x", "made-up")], text), left, "{what}");
    }
}

/// Two values of one length, with other bits wherever a character could hold only a few of them, leave
/// the very same output: nothing that is left tells one value from another.
#[test]
fn what_is_left_of_base64_does_not_depend_on_the_value() {
    for length in 1..=6 {
        for before in ["", "\u{1}", "\u{1}\u{1}"] {
            for after in ["", "\u{1}", "\u{1}\u{1}", "\u{1}\u{1}\u{1}"] {
                let left = ["U", "*"].map(|byte| {
                    let value = byte.repeat(length);
                    let encoded = base64::encode(format!("{before}{value}{after}").as_bytes());
                    strip(&[("x", &value)], &format!("<{encoded}>"))
                });
                let case = format!("{length} bytes between {before:?} and {after:?}");
                assert!(left[0].contains("[secret x]"), "{case}: {left:?}");
                assert_eq!(left[0], left[1], "{case}");
            }
        }
    }
}

#[test]
fn values_that_hold_or_meet_each_other_leave_nothing() {
    /// A row: the case, the secrets, the text and what is left of it.
    type Row = (
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static str,
        &'static str,
    );
    let rows: [Row; 8] = [
        (
            "one inside another",
            &[("short", "made"), ("long", "made-up")],
            "made-up made",
            "[secret long] [secret short]",
        ),
        (
            "one at the end of another",
            &[("short", "up"), ("long", "made-up")],
            "made-up up",
            "[secret long] [secret short]",
        ),
        (
            "the end of one is the start of another",
            &[("first", "made-up"), ("second", "upper")],
            "a made-upper b",
            "a [secret first][secret second] b",
        ),
        (
            "a short one whose hexadecimal is longer than a long one",
            &[("short", "aa"), ("long", "616")],
            "6161.",
            "[secret short].",
        ),
        (
            "two in a row",
            &[("x", "made-up")],
            "made-upmade-up",
            "[secret x][secret x]",
        ),
        (
            "one that overlaps itself",
            &[("x", "abcab")],
            "abcabcab.",
            "[secret x].",
        ),
        (
            "two secrets of one value",
            &[("b", "made-up"), ("a", "made-up")],
            "made-up",
            "[secret a]",
        ),
        (
            "two in a row inside base64",
            &[("x", "made-up"), ("y", "other")],
            "bWFkZS11cG90aGVy",
            "[secret x][secret y]",
        ),
    ];
    for (what, secrets, text, left) in rows {
        assert_eq!(strip(secrets, text), left, "{what}");
    }
}

/// A mark is not looked at again: a value that is a piece of it would be replaced inside it for ever.
#[test]
fn a_value_that_is_a_piece_of_a_mark_is_replaced_once() {
    let rows = [
        ("secret", "a secret.", "a [secret deploy]."),
        ("deploy", "a deploy.", "a [secret deploy]."),
        ("]", "a ].", "a [secret deploy]."),
    ];
    for (value, text, left) in rows {
        assert_eq!(strip(&[("deploy", value)], text), left, "{value}");
    }
}

#[test]
fn a_value_of_one_byte_is_replaced_in_every_spelling() {
    let rows = [
        ("as it is", "1~2", "1[secret x]2"),
        ("hexadecimal", "=7E.", "=[secret x]."),
        ("percent-encoded", "=%7e.", "=[secret x]."),
        ("base64", "fg==", "[secret x]"),
    ];
    for (what, text, left) in rows {
        assert_eq!(strip(&[("x", "~")], text), left, "{what}");
    }
}

/// The ends that can fall inside a value the program wrote as a whole.
const INSIDE_A_VALUE: [StreamEnd; 2] = [StreamEnd::RoomRanOut, StreamEnd::StillWritten];

/// A part of a value is found by nobody.
#[test]
fn nothing_is_left_of_a_value_the_end_fell_into() {
    for end in INSIDE_A_VALUE {
        for (what, spelling) in SPELLINGS {
            for kept in 1..=spelling.len() {
                let text = [".".repeat(200).as_bytes(), &spelling.as_bytes()[..kept]].concat();
                let left = strip_stream(&[("x", VALUE), ("y", "short")], &text, end);
                assert_eq!(left.end(), end, "{what}");
                assert!(left.bytes().len() > 100, "{what}: the rest is there");
                assert!(
                    left.bytes().iter().all(|byte| *byte == b'.'),
                    "{what}, {kept} bytes of it: {:?}",
                    String::from_utf8_lossy(left.bytes())
                );
            }
        }
    }
}

/// The asker chooses what the program writes. Were less left out of an output that does not end as a
/// value begins, each run would tell whether a guess of its first characters is right.
#[test]
fn how_much_is_left_out_says_nothing_of_how_a_value_begins() {
    for end in INSIDE_A_VALUE {
        let left = ["made", "xxxx"].map(|last| {
            let text = format!("{}{last}", ".".repeat(200));
            strip_stream(&[("x", "made-up")], text.as_bytes(), end)
        });
        assert_eq!(left[0], left[1], "{end:?}");
    }
}

#[test]
fn a_stream_that_is_only_still_held_loses_nothing_but_the_values_in_it() {
    let left = strip_stream(&[("x", "made-up")], b"made-up done\n", StreamEnd::StillHeld);
    assert_eq!(left.bytes(), b"[secret x] done\n");
    assert_eq!(left.end(), StreamEnd::StillHeld);
}

/// The last bytes are left out of the stripped stream and not of the one that is searched: otherwise
/// leaving them out would itself cut a value in two.
#[test]
fn a_whole_value_before_the_cut_is_replaced_wherever_it_lies() {
    for after in 0..150 {
        let text = format!("{}made-up{}", ".".repeat(200), ".".repeat(after));
        let left = strip_stream(&[("x", "made-up")], text.as_bytes(), StreamEnd::RoomRanOut);
        let left = String::from_utf8(left.into_bytes()).unwrap();
        assert_eq!(left.replace("[secret x]", "").replace('.', ""), "");
    }
}

/// A mark can be longer than what it replaces.
#[test]
fn the_two_streams_come_out_within_the_limit_they_went_in_with() {
    let name = "n".repeat(64);
    let mark = format!("[secret {name}]");
    let redactor = redactor(&[(&name, "~")]);
    let marks = ProgramOutput::MAX_BYTES / mark.len();
    let quiet = b"nothing in it".repeat(1000);

    let output = ProgramOutput {
        stdout: stream(&b"~".repeat(marks), StreamEnd::Whole),
        stderr: stream(&quiet, StreamEnd::Whole),
    };
    let left = redactor.strip(&output);
    assert_eq!(left.stdout.end(), StreamEnd::RoomRanOut);
    assert!(left.stdout.bytes().ends_with(mark.as_bytes()));
    let room = ProgramOutput::MAX_BYTES - quiet.len();
    assert_eq!(
        left.stdout.bytes().len(),
        room / mark.len() * mark.len(),
        "whole marks fill what the other stream does not need"
    );
    assert_eq!(left.stderr.bytes(), quiet, "nothing of the other is lost");
    assert_eq!(left.stderr.end(), StreamEnd::Whole);

    let output = ProgramOutput {
        stdout: stream(b"one ~", StreamEnd::Whole),
        stderr: stream(&b"~".repeat(marks), StreamEnd::Whole),
    };
    let left = redactor.strip(&output);
    assert_eq!(left.stdout.bytes(), format!("one {mark}").as_bytes());
    assert_eq!(left.stdout.end(), StreamEnd::Whole);
    assert_eq!(left.stderr.end(), StreamEnd::RoomRanOut);
    let whole = left.stdout.bytes().len() + left.stderr.bytes().len();
    assert!(whole <= ProgramOutput::MAX_BYTES);
}

#[test]
fn a_redactor_prints_no_value() {
    let shown = format!("{:?}", redactor(&[("api-token", "made-up")]));
    assert_eq!(shown, "Redactor([SecretName(\"api-token\")])");
}
