//! The port through which a declared request leaves the vault's machines (the design, chapter 2, "Ports the core
//! declares and works without"): ONE HTTP/1.1 request over a socket of the standard library for each send, and one
//! for each look-up. No HTTP crate, no TLS, no async runtime. Every read is bounded by the two values of
//! [`Network`] the opener hands in: a deadline for the whole request and a largest answer.
//!
//! What a send ends in: `Sent` with the far side's status and body when a whole answer came back, whatever its
//! status; `Failed` when no byte left (no address for the name, a request that is not one request, a refused
//! connection); `Unknown` when bytes left and no whole answer came back (a deadline that ran out after the
//! dispatch is unknown, never failed).

use core_base::fingerprint::Id;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use zeroize::{Zeroize, Zeroizing};

/// The header every send carries the act's id in, so that the far side can tell a repeat from a new request.
pub const ACT_HEADER: &str = "Idempotency-Key";

/// What the far side answered: its status and its body.
// TRIAL[join-outside-answer]: the one form of the answer a body reads belongs to the pack contract (card T12, the port operations); until the host is joined to it, this twin of two fields, encoded with postcard, is what `SendOutcome::Sent` and `LookUp::Sent` carry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideAnswer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl OutsideAnswer {
    pub fn read(bytes: &[u8]) -> Option<OutsideAnswer> {
        postcard::from_bytes(bytes).ok()
    }
    fn encode(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("an answer encodes: plain data")
    }
}

/// Where one destination's name leads on the network.
#[derive(Clone, Debug)]
pub struct Reached {
    pub address: SocketAddr,
    /// The path under which the far side tells what became of a request, asked by the act's id: `GET <path><id>`
    /// answers 200 (it is there, with its answer) or 404 (it is not). `None`: the service offers no look-up.
    pub look_up: Option<String>,
}

/// What a host is handed at open about the network: where each destination's name leads, and the two bounds of
/// every request. A name that is not in the table is not reached: its send fails before any byte leaves.
#[derive(Clone, Debug)]
pub struct Network {
    pub leads_to: BTreeMap<String, Reached>,
    /// The longest one request may take, from the connect to the last byte of the answer.
    pub deadline: Duration,
    /// The most bytes of one answer (head and body) that are read.
    pub largest_answer: usize,
}

impl Network {
    /// The network of a host that reaches no destination.
    pub fn reaching_nothing() -> Network {
        Network { leads_to: BTreeMap::new(), deadline: Duration::ZERO, largest_answer: 0 }
    }
}

/// The one value the base host hands the Gate for every port through which a request leaves.
pub struct HttpPort {
    network: Network,
    /// Where each act of this process was sent: a look-up is handed the act's id alone.
    // TRIAL[host-12]: `OutsidePort::look_up` carries the act's id and no destination, so the port remembers, in memory, where it sent each act; after a restart a look-up answers "cannot tell" and the Gate asks or sends again as the verb declares.
    sent_to: Mutex<BTreeMap<Id, String>>,
}

/// How a request was lost.
enum Lost {
    BeforeAnyByte(String),
    AfterBytesLeft,
}

impl HttpPort {
    pub fn new(network: Network) -> HttpPort {
        HttpPort { network, sent_to: Mutex::new(BTreeMap::new()) }
    }

    fn send_wire(&self, act: Id, wire: &WireRequest) -> Result<OutsideAnswer, Lost> {
        let reached = self.network.leads_to.get(&wire.destination).ok_or_else(|| {
            Lost::BeforeAnyByte(format!("this host is handed no address for the destination {:?}", wire.destination))
        })?;
        let head = head_of(wire, act).ok_or_else(|| Lost::BeforeAnyByte("the request's method, path, destination or header is not one line of HTTP".to_string()))?;
        self.sent_to.lock().unwrap_or_else(PoisonError::into_inner).insert(act, wire.destination.clone());
        self.perform(reached.address, &head, &wire.payload)
    }

    /// One request and its whole answer, inside the deadline.
    fn perform(&self, address: SocketAddr, head: &[u8], payload: &[u8]) -> Result<OutsideAnswer, Lost> {
        let until = Instant::now() + self.network.deadline;
        let left = || until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero());
        let before = |why: String| Lost::BeforeAnyByte(why);
        let mut stream = TcpStream::connect_timeout(&address, left().ok_or_else(|| before("the deadline handed to this host leaves no time to connect".to_string()))?)
            .map_err(|e| before(format!("no connection: {}", e.kind())))?;
        // From the first write on nobody can tell how much the far side took.
        stream.set_write_timeout(left()).map_err(|_| Lost::AfterBytesLeft)?;
        stream.write_all(head).and_then(|()| stream.write_all(payload)).map_err(|_| Lost::AfterBytesLeft)?;
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 8192];
        let mut head: Option<AnswerHead> = None;
        loop {
            if head.is_none() {
                if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    head = Some(AnswerHead::read(&bytes[..end], end + 4).ok_or(Lost::AfterBytesLeft)?);
                }
            }
            if let Some(AnswerHead { status, body_at, length: Some(length) }) = head {
                if bytes.len() >= body_at + length {
                    return Ok(OutsideAnswer { status, body: bytes[body_at..body_at + length].to_vec() });
                }
            }
            stream.set_read_timeout(Some(left().ok_or(Lost::AfterBytesLeft)?)).map_err(|_| Lost::AfterBytesLeft)?;
            match stream.read(&mut chunk) {
                // The far side closed: an answer that named no length ends here, any other is cut short.
                Ok(0) => {
                    return match head {
                        Some(AnswerHead { status, body_at, length: None }) => Ok(OutsideAnswer { status, body: bytes.split_off(body_at) }),
                        _ => Err(Lost::AfterBytesLeft),
                    };
                }
                Ok(n) if bytes.len() + n <= self.network.largest_answer => bytes.extend_from_slice(&chunk[..n]),
                _ => return Err(Lost::AfterBytesLeft),
            }
        }
    }
}

impl OutsidePort for HttpPort {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let Some(mut wire) = WireRequest::read(request) else {
            return SendOutcome::Failed { why: "the port was handed no wire request".to_string() };
        };
        let outcome = self.send_wire(act, &wire);
        if let Some((_, value)) = wire.header.as_mut() {
            value.zeroize();
        }
        match outcome {
            Ok(answer) => SendOutcome::Sent { answer: answer.encode() },
            Err(Lost::BeforeAnyByte(why)) => SendOutcome::Failed { why },
            Err(Lost::AfterBytesLeft) => SendOutcome::Unknown,
        }
    }

    fn look_up(&self, act: Id) -> LookUp {
        let sent_to = self.sent_to.lock().unwrap_or_else(PoisonError::into_inner).get(&act).cloned();
        let asked = sent_to.and_then(|name| self.network.leads_to.get(&name).and_then(|r| Some((r.address, r.look_up.clone()?, name))));
        let Some((address, path, name)) = asked else { return LookUp::CannotTell };
        let head = format!("GET {path}{} HTTP/1.1\r\nHost: {name}\r\nConnection: close\r\n\r\n", act.to_hex());
        match self.perform(address, head.as_bytes(), &[]) {
            Ok(answer) if answer.status == 200 => LookUp::Sent { answer: answer.encode() },
            Ok(answer) if answer.status == 404 => LookUp::NotThere,
            _ => LookUp::CannotTell,
        }
    }
}

/// The head of one request, with the header the broker placed: it holds the secret's bytes until it is dropped,
/// and is wiped then. `None`: a part of the request would break the line it is written on.
fn head_of(wire: &WireRequest, act: Id) -> Option<Zeroizing<Vec<u8>>> {
    let (name, value) = wire.header.as_ref().map_or(("", &[][..]), |(name, value)| (name.as_str(), value.as_slice()));
    let word = |text: &str| !text.bytes().any(|b| b.is_ascii_control() || b == b' ');
    if wire.method.is_empty() || !wire.path.starts_with('/') || ![wire.method.as_str(), &wire.path, &wire.destination, name].into_iter().all(word) || value.iter().any(u8::is_ascii_control) {
        return None;
    }
    let mut head = Zeroizing::new(Vec::with_capacity(256 + wire.path.len() + wire.destination.len() + name.len() + value.len()));
    write!(head, "{} {} HTTP/1.1\r\nHost: {}\r\n{ACT_HEADER}: {}\r\nContent-Length: {}\r\nConnection: close\r\n", wire.method, wire.path, wire.destination, act.to_hex(), wire.payload.len()).ok()?;
    if wire.header.is_some() {
        head.extend_from_slice(name.as_bytes());
        head.extend_from_slice(b": ");
        head.extend_from_slice(value);
        head.extend_from_slice(b"\r\n");
    }
    head.extend_from_slice(b"\r\n");
    Some(head)
}

/// What the head of an answer says: the status, where the body starts, and its length when the head names one.
#[derive(Clone, Copy)]
struct AnswerHead {
    status: u16,
    body_at: usize,
    length: Option<usize>,
}

impl AnswerHead {
    /// `None`: not the head of an HTTP answer, or a body in a transfer coding this port does not read.
    fn read(head: &[u8], body_at: usize) -> Option<AnswerHead> {
        let head = std::str::from_utf8(head).ok()?;
        let mut lines = head.split("\r\n");
        let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
        let mut length = None;
        for (name, value) in lines.filter_map(|line| line.split_once(':')) {
            if name.trim().eq_ignore_ascii_case("transfer-encoding") {
                return None;
            }
            if name.trim().eq_ignore_ascii_case("content-length") {
                length = Some(value.trim().parse().ok()?);
            }
        }
        Some(AnswerHead { status, body_at, length })
    }
}
