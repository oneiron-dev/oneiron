//! A deterministic HTTP/1.1 service on this machine's loopback, for tests of what leaves a vault through the base
//! host's outside port (the design, chapter 2, "Ports the core declares and works without").
//!
//! A test hands [`Service::start`] its routes as values (a method, a path pattern, a function from the request to a
//! status and a body). The service listens on a loopback port the system picks, on one thread of its own, takes one
//! request per connection, answers it from the first route that matches (no route: 404), and records every request
//! it saw ([`Service::seen`]). A route that answers [`Answer::as_written`] has its bytes written to the connection as
//! they are, so a test can be a far side that breaks the rules of an answer. It reads no clock and sleeps nowhere: where it waits, it waits for the client's side
//! of the connection to close. A test tells it to fail in three ways: [`Service::refuse_connections`],
//! [`Mode::NeverAnswer`] and [`Mode::AnswerTooLate`], for every request from now on ([`Service::set`]) or for the
//! next one alone ([`Service::set_for_next`]).

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

/// One request as the service saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub method: String,
    /// The path as it was sent, with its query.
    pub path: String,
    /// Every header, in the order sent; the names as sent.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Seen {
    /// The value of the first header of this name (any case).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// What a route answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    /// True: `body` is the whole answer, written as it is, and the service writes no head of its own.
    as_written: bool,
}

impl Answer {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Answer {
        Answer { status, body: body.into(), as_written: false }
    }
    /// An answer whose bytes are written to the connection as they are, head and all, before the service closes
    /// it: a length that is not the body's, a transfer coding, no length at all, a body cut short.
    pub fn as_written(bytes: impl Into<Vec<u8>>) -> Answer {
        Answer { status: 0, body: bytes.into(), as_written: true }
    }
}

/// One route: a method, a path pattern and the function that answers. The pattern is the whole path (the query
/// apart), or a prefix when it ends in `*`.
pub struct Route {
    method: String,
    path: String,
    answer: Box<dyn Fn(&Seen) -> Answer + Send>,
}

impl Route {
    pub fn new(method: &str, path: &str, answer: impl Fn(&Seen) -> Answer + Send + 'static) -> Route {
        Route { method: method.to_string(), path: path.to_string(), answer: Box::new(answer) }
    }
    fn takes(&self, seen: &Seen) -> bool {
        let path = seen.path.split('?').next().unwrap_or_default();
        let fits = match self.path.strip_suffix('*') {
            Some(prefix) => path.starts_with(prefix),
            None => path == self.path,
        };
        fits && self.method.eq_ignore_ascii_case(&seen.method)
    }
}

/// How the service treats the requests it takes from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The route answers.
    Answer,
    /// The request is taken and recorded, no route runs, and no answer is ever written: the connection is held
    /// until the client gives up.
    NeverAnswer,
    /// The request is taken and recorded and its route runs (what the far side does is done), but the answer is
    /// written only after the client gave up: the client never reads it.
    AnswerTooLate,
}

struct Shared {
    seen: Mutex<Vec<Seen>>,
    /// The mode in force, and the mode of the next request alone when a test set one.
    mode: Mutex<(Mode, Option<Mode>)>,
    closed: AtomicBool,
}

/// The running service. Dropping it stops the thread and frees the port.
pub struct Service {
    address: SocketAddr,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Service {
    /// Starts the service on a loopback port the system picks.
    pub fn start(routes: Vec<Route>) -> Service {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a loopback port");
        let address = listener.local_addr().expect("the port the system picked");
        let shared = Arc::new(Shared { seen: Mutex::new(Vec::new()), mode: Mutex::new((Mode::Answer, None)), closed: AtomicBool::new(false) });
        let theirs = shared.clone();
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if theirs.closed.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(stream) = stream {
                    serve(stream, &routes, &theirs);
                }
            }
        });
        Service { address, shared, thread: Some(thread) }
    }

    /// Where the service listens: the address a test hands the host for a destination's name.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Every request seen so far, in the order taken.
    pub fn seen(&self) -> Vec<Seen> {
        self.shared.seen.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Sets how the requests taken from now on are treated.
    pub fn set(&self, mode: Mode) {
        *self.shared.mode.lock().unwrap_or_else(PoisonError::into_inner) = (mode, None);
    }

    /// Sets how the next request alone is treated; the ones after it are treated as before.
    pub fn set_for_next(&self, mode: Mode) {
        self.shared.mode.lock().unwrap_or_else(PoisonError::into_inner).1 = Some(mode);
    }

    /// Stops listening: from now on a connection to [`Service::address`] is refused. What was seen stays readable.
    pub fn refuse_connections(&mut self) {
        let Some(thread) = self.thread.take() else { return };
        self.shared.closed.store(true, Ordering::SeqCst);
        // The thread waits in `accept`: one connection of our own wakes it, and it lets the listener go.
        drop(TcpStream::connect(self.address));
        thread.join().expect("the service's thread ends");
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.refuse_connections();
    }
}

/// One connection: one request in, at most one answer out.
fn serve(mut stream: TcpStream, routes: &[Route], shared: &Shared) {
    let Some(seen) = read_request(&mut stream) else { return };
    shared.seen.lock().unwrap_or_else(PoisonError::into_inner).push(seen.clone());
    let mode = {
        let mut mode = shared.mode.lock().unwrap_or_else(PoisonError::into_inner);
        mode.1.take().unwrap_or(mode.0)
    };
    if mode == Mode::NeverAnswer {
        return until_the_client_gives_up(&mut stream);
    }
    let answer = routes.iter().find(|r| r.takes(&seen)).map_or(Answer::new(404, ""), |r| (r.answer)(&seen));
    if mode == Mode::AnswerTooLate {
        until_the_client_gives_up(&mut stream);
    }
    let head = if answer.as_written { String::new() } else { format!("HTTP/1.1 {} -\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", answer.status, answer.body.len()) };
    // A client that gave up took no byte of this; nothing to tell.
    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&answer.body));
    let _ = stream.shutdown(Shutdown::Both);
}

/// Waits, with no clock, until the client closes its side or the connection breaks.
fn until_the_client_gives_up(stream: &mut TcpStream) {
    let mut rest = [0u8; 64];
    while matches!(stream.read(&mut rest), Ok(n) if n > 0) {}
}

/// Reads one request: the head up to the empty line, then as many bytes of body as `Content-Length` says. `None`: the
/// connection closed before a whole request came (the wake of [`Service::refuse_connections`] is one such).
fn read_request(stream: &mut TcpStream) -> Option<Seen> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        match stream.read(&mut chunk) {
            Ok(n) if n > 0 => bytes.extend_from_slice(&chunk[..n]),
            _ => return None,
        }
    };
    let head = String::from_utf8_lossy(&bytes[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, path) = (first.next()?.to_string(), first.next()?.to_string());
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(n, v)| (n.trim().to_string(), v.trim().to_string())).collect();
    let mut seen = Seen { method, path, headers, body: bytes.split_off(head_end + 4) };
    let length: usize = seen.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    while seen.body.len() < length {
        match stream.read(&mut chunk) {
            Ok(n) if n > 0 => seen.body.extend_from_slice(&chunk[..n]),
            _ => return None,
        }
    }
    Some(seen)
}
