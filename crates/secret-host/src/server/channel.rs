//! Messages over one connection, and what can be seen of the other end.

use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};

use yw_secret::wire::{self, Answer, ErrorCode, Problem, Request};

use super::answers::failed;

/// How much is read at once. A length that is announced costs nothing until that much arrives.
const PART: usize = 64 * 1024;

/// A connection. Neither end can make this one wait for longer than it is told to.
pub(super) struct Channel<'a> {
    stream: &'a UnixStream,
}

/// Why there is no request.
#[derive(Debug)]
pub(super) enum Unheard {
    /// The other end is gone, or took too long. Nobody waits for an answer.
    Gone,
    /// What came is none, and this is the answer to it.
    Wrong(Problem),
}

impl<'a> Channel<'a> {
    /// Over `stream`, whose reads and writes do not wait.
    pub(super) fn new(stream: &'a UnixStream) -> Self {
        Self { stream }
    }

    /// The next request, when all of it comes before `until`.
    pub(super) fn hear(&self, until: Instant) -> Result<Request, Unheard> {
        let header = self.read(size_of::<u32>(), until)?;
        let header = header.try_into().map_err(|_| Unheard::Gone)?;
        let length = wire::message_length(header).map_err(|error| {
            Unheard::Wrong(Problem {
                code: ErrorCode::TooLong,
                message: error.to_string(),
            })
        })?;
        let message = self.read(length, until)?;
        // What is wrong with it would repeat pieces of it.
        serde_json::from_slice(&message).map_err(|_| malformed("that is no request"))
    }

    /// Sends `answer` and waits for it to be taken, at most for `limit`.
    pub(super) fn say(&self, answer: &Answer, limit: Duration) {
        let framed = framed(answer).or_else(|code| {
            framed(&failed(
                code,
                "the answer does not fit into a message, or cannot be written as one",
            ))
        });
        if let Ok(message) = framed {
            // One who does not take it, or is gone, does not get it.
            let _ = self.write(&message, Instant::now() + limit);
        }
    }

    /// Whether nothing has come since the last message, the end of the connection included.
    pub(super) fn is_quiet(&self) -> bool {
        !self.wait(PollFlags::POLLIN, Some(Instant::now()))
    }

    /// Waits until something comes: a byte, the end of the other side or of the whole connection, or the
    /// word of another thread that has shut down reading here.
    pub(super) fn watch(&self) {
        self.wait(PollFlags::POLLIN, None);
    }

    fn read(&self, length: usize, until: Instant) -> Result<Vec<u8>, Unheard> {
        let mut bytes = Vec::new();
        let mut part = vec![0; PART.min(length)];
        let mut stream = self.stream;
        while bytes.len() < length {
            // Looked at for every part, so that one byte now and then buys no time.
            if !self.wait(PollFlags::POLLIN, Some(until)) {
                return Err(Unheard::Gone);
            }
            let wanted = part.len().min(length - bytes.len());
            match stream.read(&mut part[..wanted]) {
                Ok(0) => return Err(Unheard::Gone),
                Ok(count) => bytes.extend_from_slice(&part[..count]),
                Err(error) if is_for_later(&error) => {}
                Err(_) => return Err(Unheard::Gone),
            }
        }
        Ok(bytes)
    }

    fn write(&self, mut bytes: &[u8], until: Instant) -> io::Result<()> {
        let mut stream = self.stream;
        while !bytes.is_empty() {
            match stream.write(bytes) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(count) => bytes = &bytes[count..],
                Err(error) if is_for_later(&error) => {}
                Err(error) => return Err(error),
            }
            if !bytes.is_empty() && !self.wait(PollFlags::POLLOUT, Some(until)) {
                return Err(ErrorKind::TimedOut.into());
            }
        }
        Ok(())
    }

    /// Waits for one of `events` or the end of the connection, and says whether that came first.
    fn wait(&self, events: PollFlags, until: Option<Instant>) -> bool {
        wait(&mut [PollFd::new(self.stream.as_fd(), events)], until)
    }
}

/// A problem with what came, which says nothing of what that was.
pub(super) fn malformed(message: &str) -> Unheard {
    Unheard::Wrong(Problem {
        code: ErrorCode::Malformed,
        message: message.to_owned(),
    })
}

/// Waits until `first` can be read, which it says, or `second` can, or it is `until`.
pub(super) fn wait_for_any(
    first: BorrowedFd<'_>,
    second: Option<BorrowedFd<'_>>,
    until: Instant,
) -> bool {
    let mut watched: Vec<_> = [Some(first), second]
        .into_iter()
        .flatten()
        .map(|end| PollFd::new(end, PollFlags::POLLIN))
        .collect();
    wait(&mut watched, Some(until))
        && watched
            .first()
            .and_then(PollFd::revents)
            .is_some_and(|came| !came.is_empty())
}

/// Waits until something comes of `watched`, and says whether it did before `until`.
fn wait(watched: &mut [PollFd<'_>], until: Option<Instant>) -> bool {
    loop {
        let limit = until.map_or(PollTimeout::NONE, |until| {
            let left = until.saturating_duration_since(Instant::now());
            // Rounded up, so that the last part of a millisecond is waited for and not spun away.
            let left = if left.is_zero() {
                left
            } else {
                left + Duration::from_millis(1)
            };
            PollTimeout::try_from(left).unwrap_or(PollTimeout::MAX)
        });
        match poll(watched, limit) {
            Ok(0) if until.is_some_and(|until| Instant::now() < until) => {}
            Ok(0) if until.is_some() => return false,
            Ok(0) | Err(Errno::EINTR | Errno::EAGAIN) => {}
            // One that cannot be watched is as good as gone, which the next read or write says.
            Ok(_) | Err(_) => return true,
        }
    }
}

/// `answer` as it travels, or the code of why it does not.
fn framed(answer: &Answer) -> Result<Vec<u8>, ErrorCode> {
    let mut message = vec![0; size_of::<u32>()];
    serde_json::to_writer(&mut message, answer).map_err(|_| ErrorCode::Internal)?;
    let length = message.len() - size_of::<u32>();
    let header = wire::header(length).map_err(|_| ErrorCode::TooLong)?;
    message[..header.len()].copy_from_slice(&header);
    Ok(message)
}

fn is_for_later(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
}
