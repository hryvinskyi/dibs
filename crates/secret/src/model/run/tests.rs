use zeroize::Zeroizing;

use crate::model::*;

fn output(stdout: StreamEnd, stderr: StreamEnd) -> ProgramOutput {
    ProgramOutput {
        stdout: CapturedStream {
            bytes: Zeroizing::new(b"out\xff\x00".to_vec()),
            end: stdout,
        },
        stderr: CapturedStream {
            bytes: Zeroizing::new(b"err".to_vec()),
            end: stderr,
        },
    }
}

#[test]
fn an_output_is_read_back_as_it_was_kept() {
    for output in [
        output(StreamEnd::RoomRanOut, StreamEnd::Whole),
        output(StreamEnd::StillHeld, StreamEnd::StillWritten),
        ProgramOutput::default(),
    ] {
        assert_eq!(ProgramOutput::decode(&output.encode()), Ok(output));
    }
}

#[test]
fn bytes_that_are_no_whole_output_are_not_taken_for_one() {
    let bytes = output(StreamEnd::RoomRanOut, StreamEnd::Whole).encode();
    assert!(ProgramOutput::decode(&bytes).is_ok());
    for length in 0..bytes.len() {
        let cut = &bytes[..length];
        assert_eq!(ProgramOutput::decode(cut), Err(OutputFormatError));
    }
    let longer = [bytes.as_slice(), b"\0"].concat();
    assert_eq!(ProgramOutput::decode(&longer), Err(OutputFormatError));
    // The format's name and its length, and then how the first stream ended.
    let mut ended_in_no_known_way = bytes.to_vec();
    ended_in_no_known_way[8 + b"yw-secret output v1".len()] = 4;
    assert_eq!(
        ProgramOutput::decode(&ended_in_no_known_way),
        Err(OutputFormatError)
    );
    let mut of_another_version = bytes.to_vec();
    of_another_version[0] ^= 1;
    assert_eq!(
        ProgramOutput::decode(&of_another_version),
        Err(OutputFormatError)
    );
}
