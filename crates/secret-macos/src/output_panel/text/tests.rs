use yw_secret::model::{CapturedStream, ProgramOutput, StreamEnd};

use super::panel_text;

fn stream(bytes: &[u8], end: StreamEnd) -> CapturedStream {
    CapturedStream {
        bytes: bytes.to_vec().into(),
        end,
    }
}

#[test]
fn each_stream_is_under_its_heading_and_safe_to_show() {
    let text = panel_text(&ProgramOutput {
        stdout: stream(b"first\nsecond \x1b[2J\xff\n", StreamEnd::Whole),
        stderr: stream(b"", StreamEnd::Whole),
    });

    let (out, err) = text.split_once("Standard error").unwrap();
    assert!(out.contains("Standard output"), "{out}");
    assert!(
        out.contains("1  first\n2  second ⟨U+001B⟩[2J\u{fffd}"),
        "{out}"
    );
    assert!(err.contains("nothing"), "an empty stream says so: {err}");
}

#[test]
fn a_stream_that_did_not_end_by_itself_says_why() {
    let reasons = [
        (StreamEnd::RoomRanOut, "more than was kept"),
        (StreamEnd::StillHeld, "still had this stream open"),
        (StreamEnd::StillWritten, "was still writing"),
    ];
    for (end, _) in [(StreamEnd::Whole, "")].iter().chain(&reasons) {
        let text = panel_text(&ProgramOutput {
            stdout: stream(b"out", *end),
            stderr: stream(b"err", StreamEnd::Whole),
        });

        let (out, err) = text.split_once("Standard error").unwrap();
        for (other, reason) in reasons {
            assert_eq!(out.contains(reason), other == *end, "{end:?}: {out}");
            assert!(!err.contains(reason), "{end:?}: {err}");
        }
    }
}
