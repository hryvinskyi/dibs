//! The other end of the socket, as a command line or any other program of the same user has it.

use std::io::{ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;

use yw_secret::model::SecretName;
use yw_secret::wire::{self, Answer, PROTOCOL, Request, RunOutput};

use super::machine::FAILED_AFTER;

/// The value of every secret of these tests, and what its base64 starts with.
pub const VALUE: &str = "made-up value";
pub const ENCODED: &str = "bWFkZS11cCB2YWx1Z";

pub struct Caller {
    pub stream: UnixStream,
}

/// `message` as it travels.
pub fn framed(message: &[u8]) -> Vec<u8> {
    let header = wire::header(message.len()).unwrap();
    [header.as_slice(), message].concat()
}

pub fn written(request: &Request) -> Vec<u8> {
    framed(&serde_json::to_vec(request).unwrap())
}

/// The end of the connection, as the end of its process brings it. The tests start programs in this very
/// process, and one of them may have got the socket too: to close it here alone would not end it.
impl Drop for Caller {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

impl Caller {
    pub fn connect(socket: &Path) -> Self {
        let stream = UnixStream::connect(socket).unwrap();
        stream.set_read_timeout(Some(FAILED_AFTER)).unwrap();
        Self { stream }
    }

    /// Says which protocol it speaks and waits for the answer.
    pub fn greet(&mut self) {
        self.send(&Request::Hello { protocol: PROTOCOL });
        assert_eq!(self.hear(), Some(Answer::Hello { protocol: PROTOCOL }));
    }

    pub fn send(&mut self, request: &Request) {
        self.stream.write_all(&written(request)).unwrap();
    }

    /// The next answer, or none when the connection ended. **No answer holds the value**, so each is
    /// looked at for it here, whatever the test is about.
    pub fn hear(&mut self) -> Option<Answer> {
        let mut header = [0; 4];
        match self.stream.read_exact(&mut header) {
            Ok(()) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset
                ) =>
            {
                return None;
            }
            Err(error) => panic!("no answer and no end: {error}"),
        }
        let mut message = vec![0; wire::message_length(header).unwrap()];
        self.stream.read_exact(&mut message).unwrap();
        let text = String::from_utf8(message).unwrap();
        holds_no_value(&text);
        let answer = serde_json::from_str(&text).unwrap();
        if let Answer::Run(run) = &answer
            && let RunOutput::Returned(output) = &run.output
        {
            for stream in [&output.stdout, &output.stderr] {
                holds_no_value(&String::from_utf8_lossy(&stream.bytes.0));
            }
        }
        Some(answer)
    }
}

fn holds_no_value(text: &str) {
    for part in [VALUE, ENCODED] {
        assert!(!text.contains(part), "a value went over the socket: {text}");
    }
}

pub fn names(names: &[&str]) -> Vec<SecretName> {
    names.iter().map(|name| name.parse().unwrap()).collect()
}
