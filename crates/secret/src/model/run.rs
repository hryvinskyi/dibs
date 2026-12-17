//! One run: the values it is given, how it ended and what it wrote.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use zeroize::Zeroizing;

use super::digest::hex_value;
use super::encoding::{Length, Sink, Source};
use super::names::{SecretName, VariableName};
use super::value::SecretValue;

/// The id of a run, for the person to open its private output by: 16 lowercase hexadecimal digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunId([u8; 8]);

hex_value!(RunId, 8);

/// A value under the variable its program looks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunValue {
    /// The variable.
    pub variable: VariableName,
    /// The secret's name.
    pub secret: SecretName,
    /// Its value.
    pub value: SecretValue,
}

/// The values of one run, one for each variable, in the order of the variables' names. They are wiped
/// when this is dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunValues(Vec<RunValue>);

impl RunValues {
    pub(super) const fn new(values: Vec<RunValue>) -> Self {
        Self(values)
    }

    /// Each variable with its value.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &RunValue> {
        self.0.iter()
    }
}

/// How a program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
    /// With this exit status.
    Status(i32),
    /// By this signal.
    Signal(i32),
}

/// How one of the two streams of a program came to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamEnd {
    /// Nobody could write to it any more, and all that was written is there.
    #[default]
    Whole,
    /// More was written than was kept, or the marks in the place of the values took more room than there
    /// was.
    RoomRanOut,
    /// A process the program left behind still had it open when the run ended, and had written nothing
    /// for a moment. All that was written until then is there.
    StillHeld,
    /// A process the program left behind was still writing when the run ended. The last of it can be the
    /// beginning of something longer.
    StillWritten,
}

impl StreamEnd {
    /// Whether the last bytes can be the beginning of something that was written as a whole.
    pub const fn can_be_within_a_write(self) -> bool {
        match self {
            Self::Whole | Self::StillHeld => false,
            Self::RoomRanOut | Self::StillWritten => true,
        }
    }

    /// What stands for it in an output that is kept.
    const fn byte(self) -> u8 {
        match self {
            Self::Whole => 0,
            Self::RoomRanOut => 1,
            Self::StillHeld => 2,
            Self::StillWritten => 3,
        }
    }

    /// The one that `byte` stands for.
    fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::Whole,
            Self::RoomRanOut,
            Self::StillHeld,
            Self::StillWritten,
        ]
        .into_iter()
        .find(|end| end.byte() == byte)
    }
}

/// What a program wrote to one of its two streams. It may hold values, so its `Debug` shows its length
/// only and it is wiped when it is dropped.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct CapturedStream {
    /// The bytes, as written.
    pub bytes: Zeroizing<Vec<u8>>,
    /// How it came to its end.
    pub end: StreamEnd,
}

impl fmt::Debug for CapturedStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "CapturedStream({} bytes, {:?})",
            self.bytes.len(),
            self.end
        )
    }
}

/// What a program wrote, its two streams apart: merged, a line of one could split a value in the other
/// and hide it from whoever looks for it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProgramOutput {
    /// Its standard output.
    pub stdout: CapturedStream,
    /// Its standard error.
    pub stderr: CapturedStream,
}

/// What became of a program that was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// How it ended.
    pub ended: Ended,
    /// What it wrote.
    pub output: ProgramOutput,
}

/// What an output starts with as it is kept. Another encoding takes another version.
const FORMAT: &[u8] = b"yw-secret output v1";

/// The bytes are no output this build keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("what was kept of a program's output cannot be read")]
pub struct OutputFormatError;

impl ProgramOutput {
    /// The most that is kept of the two streams together, in bytes. What a program writes past it is
    /// read and dropped, and no more than this is returned.
    pub const MAX_BYTES: usize = 10 * 1024 * 1024;

    /// The output as it is kept, before it is sealed. The buffer is wiped when it is dropped.
    ///
    /// The field `yw-secret output v1`; then for the standard output and the standard error, in this
    /// order, a byte for how it came to its end and the field of its bytes. That byte is 0 for a whole
    /// stream, 1 when the room ran out, 2 when it was still held and 3 when it was still written. A field
    /// is the number of its bytes, 8 bytes with the highest first, and the bytes.
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        let mut length = Length::default();
        self.write(&mut length);
        let mut bytes = Zeroizing::new(Vec::with_capacity(length.0));
        self.write(&mut *bytes);
        bytes
    }

    /// Reads an output back. Wiping `bytes` is the caller's.
    ///
    /// # Errors
    /// [`OutputFormatError`] for anything but exactly the bytes [`encode`](Self::encode) gives.
    pub fn decode(bytes: &[u8]) -> Result<Self, OutputFormatError> {
        let mut source = Source::new(bytes);
        Self::read(&mut source)
            .filter(|_| source.is_empty())
            .ok_or(OutputFormatError)
    }

    fn write(&self, sink: &mut impl Sink) {
        sink.field(FORMAT);
        for stream in [&self.stdout, &self.stderr] {
            sink.put(&[stream.end.byte()]);
            sink.field(&stream.bytes);
        }
    }

    fn read(source: &mut Source<'_>) -> Option<Self> {
        if source.field()? != FORMAT {
            return None;
        }
        let stream = |source: &mut Source<'_>| {
            Some(CapturedStream {
                end: StreamEnd::from_byte(source.byte()?)?,
                bytes: Zeroizing::new(source.field()?.to_vec()),
            })
        };
        Some(Self {
            stdout: stream(source)?,
            stderr: stream(source)?,
        })
    }
}

#[cfg(test)]
mod tests;
