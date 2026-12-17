//! Something else at the socket's place: it belongs to the person, as everything an agent starts does.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::thread;

use yw_secret::wire::{self, Answer, PROTOCOL};

use crate::machine::set_bits;

/// Makes the socket's directory under `home`, and a socket at `path` in it on which `answer` is said to
/// every request; without one, the connection ends.
pub fn listen(path: &Path, answer: Option<Answer>) {
    let listener = UnixListener::bind(path).unwrap();
    set_bits(path, 0o600);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let _ = talk(&mut stream.unwrap(), answer.as_ref());
        }
    });
}

/// The socket's directory under `home`, made as the host process makes it.
pub fn directory(home: &Path) -> std::path::PathBuf {
    let directory = wire::directory(home);
    fs::create_dir_all(&directory).unwrap();
    set_bits(&directory, 0o700);
    directory
}

fn talk(stream: &mut UnixStream, answer: Option<&Answer>) -> std::io::Result<()> {
    hear(stream)?;
    say(stream, &Answer::Hello { protocol: PROTOCOL })?;
    hear(stream)?;
    answer.map_or(Ok(()), |answer| say(stream, answer))
}

fn hear(stream: &mut UnixStream) -> std::io::Result<()> {
    let mut header = [0; 4];
    stream.read_exact(&mut header)?;
    let mut message = vec![0; wire::message_length(header).unwrap()];
    stream.read_exact(&mut message)
}

fn say(stream: &mut UnixStream, answer: &Answer) -> std::io::Result<()> {
    let message = serde_json::to_vec(answer)?;
    stream.write_all(&wire::header(message.len()).unwrap())?;
    stream.write_all(&message)
}
