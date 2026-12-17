//! A program's output on its way to the one who asked.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::base64;
use crate::model::{ProgramOutput, StreamEnd, StrippedOutput, StrippedStream};
use crate::wire::MAX_MESSAGE_BYTES;

/// The longest output fits into one message with room for what is said beside it.
const _: () = assert!(ProgramOutput::MAX_BYTES.div_ceil(3) * 4 + 64 * 1024 <= MAX_MESSAGE_BYTES);

/// Bytes a program wrote, after the values were taken out of them. They need not be text, so they
/// travel as base64 and not as the text they look like; as an array of numbers they would pass the
/// message's limit. `Debug` shows their length only.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct OutputBytes(pub Vec<u8>);

impl fmt::Debug for OutputBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OutputBytes({} bytes)", self.0.len())
    }
}

impl Serialize for OutputBytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&base64::encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for OutputBytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        base64::decode(&String::deserialize(deserializer)?)
            .map(Self)
            .ok_or_else(|| de::Error::custom("output is not base64"))
    }
}

/// One stream of a program's output.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ReturnedStream {
    /// The bytes, without the values.
    pub bytes: OutputBytes,
    /// How it came to its end, and so whether something is missing and why.
    pub end: StreamEnd,
}

/// A program's output, its two streams apart.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ReturnedOutput {
    /// Its standard output.
    pub stdout: ReturnedStream,
    /// Its standard error.
    pub stderr: ReturnedStream,
}

impl From<StrippedOutput> for ReturnedOutput {
    fn from(output: StrippedOutput) -> Self {
        Self {
            stdout: output.stdout.into(),
            stderr: output.stderr.into(),
        }
    }
}

impl From<StrippedStream> for ReturnedStream {
    fn from(stream: StrippedStream) -> Self {
        Self {
            end: stream.end(),
            bytes: OutputBytes(stream.into_bytes()),
        }
    }
}
