//! What the command line and the host process say to each other over the socket.
//!
//! A connection carries messages both ways. Each is one JSON document of at most
//! [`MAX_MESSAGE_BYTES`], after its length as [`header`] writes it. The first is a [`Request::Hello`];
//! a host process that speaks another version of the protocol answers with
//! [`ErrorCode::OtherProtocol`] and closes. The one who asks waits for the answer to the hello, sends one
//! request and reads one answer, and the connection ends. Until that answer it keeps both directions open
//! and sends nothing more: to close one, or to send a byte, withdraws the request.
//!
//! **No request and no answer has a field that can hold the value of a secret.** Any program of the
//! same user can take the socket's place or connect to it, so a value that travelled here could be
//! read by the very agent it is kept from. A value is typed in the host process's own window, and a
//! request to set one carries its name alone. What a program wrote comes back with the values taken
//! out of it.

mod answer;
mod output;
mod request;

pub use answer::{
    Answer, CheckAnswer, ErrorCode, LogAnswer, Problem, RuleLine, RunAnswer, RunOutput,
    SummaryAnswer,
};
pub use output::{OutputBytes, ReturnedOutput, ReturnedStream};
pub use request::Request;

use std::path::{Path, PathBuf};

use thiserror::Error;

/// The version of the protocol this build speaks. It changes whenever a message an older build sends
/// or reads would be taken otherwise.
pub const PROTOCOL: u32 = 1;

/// The longest message, in bytes, without its header.
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

/// The host process's own directory, under the person's home. `yw` keeps its state in a directory of its
/// own name, and chooses that by whether it is there, so nothing here may stand in it.
const DIRECTORY: &str = "Library/Application Support/yw-secret/host";

/// The socket's name in that directory.
const SOCKET: &str = "host.sock";

/// The host process's directory under `home`. It is the same for the host process, which takes the
/// home from the account's record, and for the command line, which takes it from `HOME`; no setting
/// moves it.
pub fn directory(home: &Path) -> PathBuf {
    home.join(DIRECTORY)
}

/// The socket under `home`.
pub fn socket(home: &Path) -> PathBuf {
    directory(home).join(SOCKET)
}

/// A message is longer than [`MAX_MESSAGE_BYTES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a message has at most {MAX_MESSAGE_BYTES} bytes")]
pub struct TooLong;

/// The four bytes that go before a message of `length` bytes: that number, the highest byte first.
///
/// # Errors
/// [`TooLong`] when the message may not be sent.
pub fn header(length: usize) -> Result<[u8; 4], TooLong> {
    u32::try_from(length)
        .ok()
        .filter(|_| length <= MAX_MESSAGE_BYTES)
        .map(u32::to_be_bytes)
        .ok_or(TooLong)
}

/// The length of the message after `header`, known before any of it is read or room is made for it.
///
/// # Errors
/// [`TooLong`] when the message is not to be read.
pub fn message_length(header: [u8; 4]) -> Result<usize, TooLong> {
    usize::try_from(u32::from_be_bytes(header))
        .ok()
        .filter(|length| *length <= MAX_MESSAGE_BYTES)
        .ok_or(TooLong)
}

#[cfg(test)]
mod tests;
