//! The port through which a declared request leaves the vault's machines (the design, chapter 2, "Ports the core
//! declares and works without"): ONE HTTP/1.1 request over a socket of the standard library for each send, and one
//! for each look-up. No HTTP crate, no TLS, no async runtime. Every read is bounded by the two values of
//! [`Network`] the opener hands in: a deadline for the whole request and a largest answer.
//!
//! What a send ends in: `Sent` with the far side's status and body when a whole answer came back, whatever its
//! status; `Failed` when no byte left (no address for the name, a request that is not one request, a refused
//! connection); `Unknown` when bytes left and no whole answer came back (a deadline that ran out after the
//! dispatch is unknown, never failed; so is an answer above the largest answer, one whose head names a length this
//! host cannot hold, one in a transfer coding, and a body cut short). An answer that names no length ends where
//! the far side closes.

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

/// What the far side answered: its status and its body. No header of the answer is kept.
// TRIAL[join-outside-answer]: the one form of the answer a body reads is the pack contract's `FarAnswer` (card T12, the port operations); until the host is joined to it, this twin of the same two fields in the same stored form (the one strict form of `core_rows::form`) is what `SendOutcome::Sent` and `LookUp::Sent` carry. The join: delete this type and name the contract's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FarAnswer {
    pub status: u16,
    #[serde(with = "core_rows::form::bytes")]
    pub body: Vec<u8>,
}

impl FarAnswer {
    pub fn read(bytes: &[u8]) -> Option<FarAnswer> {
        core_rows::form::decode(bytes).ok()
    }
    pub fn encode(&self) -> Vec<u8> {
        core_rows::form::encode(self).expect("an answer encodes: plain data")
    }
}

/// Where one destination's name leads on the network.
#[derive(Clone, Debug)]
pub struct Reached {
    pub address: SocketAddr,
    /// The path under which the far side tells what became of a request, asked by the act's id: `GET <path><id>`
    /// answers 200 (it is there; the body is the body the request itself was answered with) or 404 (it is not).
    /// The look-up tells no status of the first answer: an answer found by a look-up is kept with the status 200.
    /// `None`: the service offers no look-up.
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
    /// Where each act whose send ended unknown was sent, when that destination answers look-ups: a look-up is handed
    /// the act's id alone. An act leaves this table when a look-up tells what became of it.
    // TRIAL[host-12]: `OutsidePort::look_up` carries the act's id and no destination, so the port remembers, in memory, where an unknown send went; after a restart a look-up answers "cannot tell" and the Gate asks or sends again as the verb declares.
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

    fn send_wire(&self, act: Id, wire: &WireRequest) -> Result<FarAnswer, Lost> {
        let reached = self.network.leads_to.get(&wire.destination).ok_or_else(|| {
            Lost::BeforeAnyByte(format!("this host is handed no address for the destination {:?}", wire.destination))
        })?;
        let act_id = act.to_hex();
        // The request's own query and headers join here once the wire request carries them (card T12).
        let headers: Vec<(&str, &[u8])> = [(ACT_HEADER, act_id.as_bytes())].into_iter().chain(wire.header.iter().map(|(name, value)| (name.as_str(), value.as_slice()))).collect();
        let head = head_of(&wire.method, &wire.destination, &wire.path, &[], &headers, wire.payload.len())
            .ok_or_else(|| Lost::BeforeAnyByte("the request's method, path, destination or a header is not one line of HTTP".to_string()))?;
        let outcome = self.perform(reached.address, &head, &wire.payload);
        if matches!(outcome, Err(Lost::AfterBytesLeft)) && reached.look_up.is_some() {
            self.sent_to.lock().unwrap_or_else(PoisonError::into_inner).insert(act, wire.destination.clone());
        }
        outcome
    }

    /// One request and its whole answer, inside the deadline.
    fn perform(&self, address: SocketAddr, head: &[u8], payload: &[u8]) -> Result<FarAnswer, Lost> {
        let until = Instant::now() + self.network.deadline;
        let left = || until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero());
        let before = |why: String| Lost::BeforeAnyByte(why);
        let mut stream = TcpStream::connect_timeout(&address, left().ok_or_else(|| before("the deadline handed to this host leaves no time to connect".to_string()))?)
            .map_err(|e| before(format!("no connection: {}", e.kind())))?;
        // From the first write on nobody can tell how much the far side took.
        for mut rest in [head, payload] {
            while !rest.is_empty() {
                stream.set_write_timeout(Some(left().ok_or(Lost::AfterBytesLeft)?)).map_err(|_| Lost::AfterBytesLeft)?;
                let written = stream.write(rest).ok().filter(|n| *n > 0).ok_or(Lost::AfterBytesLeft)?;
                rest = &rest[written..];
            }
        }
        // What is read of the answer is wiped when this returns: the far side may send a login back.
        let mut bytes = Zeroizing::new(Vec::new());
        let mut chunk = Zeroizing::new([0u8; 8192]);
        let mut head: Option<AnswerHead> = None;
        loop {
            if head.is_none() {
                if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    // An answer that says it ends beyond the largest answer is never read to its end.
                    let within = |head: &AnswerHead| head.ends_at.is_none_or(|ends_at| ends_at <= self.network.largest_answer);
                    head = Some(AnswerHead::read(&bytes[..end], end + 4).filter(within).ok_or(Lost::AfterBytesLeft)?);
                }
            }
            if let Some(AnswerHead { status, body_at, ends_at: Some(ends_at) }) = head {
                if bytes.len() >= ends_at {
                    return Ok(FarAnswer { status, body: bytes[body_at..ends_at].to_vec() });
                }
            }
            stream.set_read_timeout(Some(left().ok_or(Lost::AfterBytesLeft)?)).map_err(|_| Lost::AfterBytesLeft)?;
            match stream.read(&mut chunk[..]) {
                // The far side closed: an answer that named no length ends here, any other is cut short.
                Ok(0) => {
                    return match head {
                        Some(AnswerHead { status, body_at, ends_at: None }) => Ok(FarAnswer { status, body: bytes.split_off(body_at) }),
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
        wire.payload.zeroize();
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
        let Some(head) = head_of("GET", &name, &format!("{path}{}", act.to_hex()), &[], &[], 0) else { return LookUp::CannotTell };
        let told = match self.perform(address, &head, &[]) {
            Ok(answer) if answer.status == 200 => LookUp::Sent { answer: answer.encode() },
            Ok(answer) if answer.status == 404 => LookUp::NotThere,
            _ => return LookUp::CannotTell,
        };
        self.sent_to.lock().unwrap_or_else(PoisonError::into_inner).remove(&act);
        told
    }
}

/// The head of one request: the one place a request is written. `headers` holds, in order, every header beside the
/// three this port writes itself; one of them may carry a secret's bytes, so the head is wiped when it is dropped.
/// A query's keys and values are percent-encoded. `None`: a part of the request would break the line it is written
/// on.
fn head_of(method: &str, destination: &str, path: &str, query: &[(String, String)], headers: &[(&str, &[u8])], length: usize) -> Option<Zeroizing<Vec<u8>>> {
    let word = |text: &str| !text.is_empty() && !text.bytes().any(|b| b.is_ascii_control() || b == b' ');
    let names = headers.iter().map(|(name, _)| *name);
    if !path.starts_with('/') || ![method, destination, path].into_iter().chain(names).all(word) || headers.iter().any(|(name, value)| name.contains(':') || value.iter().any(u8::is_ascii_control)) {
        return None;
    }
    let room = headers.iter().map(|(name, value)| name.len() + value.len() + 4).sum::<usize>() + query.iter().map(|(key, value)| 3 * (key.len() + value.len()) + 2).sum::<usize>();
    let mut head = Zeroizing::new(Vec::with_capacity(128 + method.len() + destination.len() + path.len() + room));
    write!(head, "{method} {path}").ok()?;
    for (n, (key, value)) in query.iter().enumerate() {
        write!(head, "{}{}={}", if n == 0 && !path.contains('?') { '?' } else { '&' }, percent(key), percent(value)).ok()?;
    }
    write!(head, " HTTP/1.1\r\nHost: {destination}\r\nContent-Length: {length}\r\nConnection: close\r\n").ok()?;
    for (name, value) in headers {
        head.extend_from_slice(name.as_bytes());
        head.extend_from_slice(b": ");
        head.extend_from_slice(value);
        head.extend_from_slice(b"\r\n");
    }
    head.extend_from_slice(b"\r\n");
    Some(head)
}

/// A query's key or value, every byte outside the unreserved set written as `%XX`.
fn percent(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// What the head of an answer says: the status, where the body starts, and where the answer ends when the head
/// names a length.
#[derive(Clone, Copy)]
struct AnswerHead {
    status: u16,
    body_at: usize,
    ends_at: Option<usize>,
}

impl AnswerHead {
    /// `None`: not the head of an HTTP answer, a body in a transfer coding this port does not read, or a length
    /// that is no number this machine counts to. The length is the far side's number: no sum is made of it
    /// unchecked.
    fn read(head: &[u8], body_at: usize) -> Option<AnswerHead> {
        let head = std::str::from_utf8(head).ok()?;
        let mut lines = head.split("\r\n");
        let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
        let mut ends_at = None;
        for (name, value) in lines.filter_map(|line| line.split_once(':')) {
            if name.trim().eq_ignore_ascii_case("transfer-encoding") {
                return None;
            }
            if name.trim().eq_ignore_ascii_case("content-length") {
                ends_at = Some(body_at.checked_add(value.trim().parse().ok()?)?);
            }
        }
        Some(AnswerHead { status, body_at, ends_at })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The door of the one place a request is written: the query is percent-encoded after the path, the headers
    /// follow in the order handed in, and a part that would break its line (a line end in a header's value or in
    /// the path) makes no request at all.
    #[test]
    fn a_request_is_written_in_one_place_and_a_part_that_breaks_its_line_makes_none() {
        let query = [("q".to_string(), "from:ann@mail.example is new".to_string()), ("max".to_string(), "5".to_string())];
        let headers: [(&str, &[u8]); 2] = [("Content-Type", b"application/json"), ("authorization", b"Bearer stand-in-access-0001")];
        let head = head_of("POST", "mail.example", "/messages", &query, &headers, 2).expect("one request");
        let expected = "POST /messages?q=from%3Aann%40mail.example%20is%20new&max=5 HTTP/1.1\r\nHost: mail.example\r\nContent-Length: 2\r\nConnection: close\r\nContent-Type: application/json\r\nauthorization: Bearer stand-in-access-0001\r\n\r\n";
        assert_eq!(std::str::from_utf8(&head), Ok(expected));
        assert!(head_of("POST", "mail.example", "/messages", &[], &[("x-made-up", b"one\r\nx-second: two")], 0).is_none());
        assert!(head_of("GET", "mail.example", "/a HTTP/1.1\r\nx-second: two", &[], &[], 0).is_none());
    }
}
