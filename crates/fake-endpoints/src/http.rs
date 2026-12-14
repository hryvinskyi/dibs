//! An HTTP/1.1 endpoint that records each request and answers from a script, or from a function
//! of the request.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{base_url, lock};

/// What the endpoint answers to one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpAnswer {
    /// The status code.
    pub status: u16,
    /// The body, sent as `application/json`.
    pub body: String,
    /// Headers sent beside the content type, length and connection, in order.
    pub headers: Vec<(String, String)>,
    /// How long the endpoint waits before it writes the answer.
    pub delay: Option<Duration>,
    /// Whether the endpoint closes the connection without writing the answer at all, as when the
    /// answer to a request that was carried out is lost on its way back.
    pub unanswered: bool,
}

impl HttpAnswer {
    /// An answer of `status` with `body`, sent at once with no header of its own.
    pub fn new(status: u16, body: &str) -> Self {
        Self {
            status,
            body: body.to_owned(),
            headers: Vec::new(),
            delay: None,
            unanswered: false,
        }
    }

    /// The same answer with the header `name: value` too.
    #[must_use]
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// The same answer, written only after `delay`.
    #[must_use]
    pub fn delayed(mut self, delay: Duration) -> Self {
        self.delay = Some(delay);
        self
    }

    /// The same answer, never written: the connection closes once the request is read.
    #[must_use]
    pub const fn unanswered(mut self) -> Self {
        self.unanswered = true;
        self
    }
}

/// A function that answers a request nothing was queued for.
pub type Responder = Arc<dyn Fn(&HttpRequest) -> HttpAnswer + Send + Sync>;

/// One request the endpoint received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// The method, such as `POST`.
    pub method: String,
    /// The path and query, as the request line has them.
    pub path: String,
    /// Each header as it arrived, the name in lower case.
    pub headers: Vec<(String, String)>,
    /// The body, as long as its `Content-Length` says.
    pub body: Vec<u8>,
}

impl HttpRequest {
    /// The value of the first header of this name, whatever its case; `None` when there is none.
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
    }

    /// The body read as UTF-8, with any invalid sequence replaced.
    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// The answers still to give, then what answers every later request.
struct Script {
    queued: VecDeque<HttpAnswer>,
    default: Responder,
}

/// What the endpoint shares with the threads that serve it.
struct Shared {
    requests: Mutex<Vec<HttpRequest>>,
    script: Mutex<Script>,
}

/// An HTTP/1.1 endpoint on an ephemeral port of the loopback address. It records each request
/// before it answers it, and answers the queued answers in order, then its default one, or what
/// its responder makes of the request. Every answer closes its connection.
pub struct FakeHttp {
    address: SocketAddr,
    shared: Arc<Shared>,
}

impl FakeHttp {
    /// An endpoint that answers `default` to every request nothing was queued for.
    ///
    /// # Errors
    /// When no port can be bound.
    pub fn start(default: HttpAnswer) -> io::Result<Self> {
        Self::responding(Arc::new(move |_: &HttpRequest| default.clone()))
    }

    /// An endpoint that answers every request nothing was queued for with what `responder` makes
    /// of it.
    ///
    /// # Errors
    /// When no port can be bound.
    pub fn responding(responder: Responder) -> io::Result<Self> {
        let default = responder;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let shared = Arc::new(Shared {
            requests: Mutex::new(Vec::new()),
            script: Mutex::new(Script {
                queued: VecDeque::new(),
                default,
            }),
        });
        let serving = Arc::clone(&shared);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let shared = Arc::clone(&serving);
                std::thread::spawn(move || serve(stream, &shared));
            }
        });
        Ok(Self { address, shared })
    }

    /// Queues `answer` for the next request that has none queued before it.
    pub fn then_answer(&self, answer: HttpAnswer) {
        lock(&self.shared.script).queued.push_back(answer);
    }

    /// Its base URL, `http://127.0.0.1:<port>`, with no trailing slash.
    pub fn url(&self) -> String {
        base_url(self.address)
    }

    /// Every request received so far, in the order they arrived.
    pub fn requests(&self) -> Vec<HttpRequest> {
        lock(&self.shared.requests).clone()
    }
}

/// Reads one request from `stream`, records it, and writes the next answer of the script.
fn serve(stream: TcpStream, shared: &Shared) {
    let Ok(writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let Ok(Some(request)) = read_request(&mut reader) else {
        return;
    };
    lock(&shared.requests).push(request.clone());
    let (queued, default) = {
        let mut script = lock(&shared.script);
        (script.queued.pop_front(), Arc::clone(&script.default))
    };
    let answer = queued.unwrap_or_else(|| default(&request));
    if answer.unanswered {
        return;
    }
    if let Some(delay) = answer.delay {
        std::thread::sleep(delay);
    }
    let _ = write_answer(writer, &answer);
}

/// The request at the start of `reader`; `None` when the connection closed before one arrived.
fn read_request(reader: &mut impl BufRead) -> io::Result<Option<HttpRequest>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let path = parts.next().unwrap_or_default().to_owned();
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 {
            break;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0_u8; length];
    reader.read_exact(&mut body)?;
    Ok(Some(HttpRequest {
        method,
        path,
        headers,
        body,
    }))
}

/// Writes `answer` as a whole HTTP/1.1 response that closes the connection.
fn write_answer(mut stream: TcpStream, answer: &HttpAnswer) -> io::Result<()> {
    let headers: String = answer
        .headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let response = format!(
        "HTTP/1.1 {} Scripted\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n{}",
        answer.status,
        answer.body.len(),
        answer.body
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()
}
