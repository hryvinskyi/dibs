//! What the output window shows, apart from AppKit.

use yw_secret::model::{CapturedStream, ProgramOutput, StreamEnd, shown_lines};

/// Both streams, each under its own heading, every line safe to show. A byte that is no text is shown
/// as the character for that.
pub(super) fn panel_text(output: &ProgramOutput) -> String {
    format!(
        "{}\n\n{}\n",
        section("Standard output", &output.stdout),
        section("Standard error", &output.stderr)
    )
}

fn section(heading: &str, stream: &CapturedStream) -> String {
    let text = if stream.bytes.is_empty() {
        "(nothing)".to_owned()
    } else {
        shown_lines(&String::from_utf8_lossy(&stream.bytes))
    };
    let reason = match stream.end {
        StreamEnd::Whole => "",
        StreamEnd::RoomRanOut => "\n(The program wrote more than was kept.)",
        StreamEnd::StillHeld => {
            "\n(A process the program left behind still had this stream open when the run ended. What it \
             wrote after that is not here.)"
        }
        StreamEnd::StillWritten => {
            "\n(A process the program left behind was still writing when the run ended. What it wrote after \
             that is not here.)"
        }
    };
    format!("{heading}\n{text}{reason}")
}

#[cfg(test)]
mod tests;
