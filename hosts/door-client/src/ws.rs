//! A blocking WebSocket door on a stream supplied by the caller. No discovery,
//! reconnect or retry: an open wire belongs to exactly one proved public key.

pub mod codec;
pub mod rpc;

use crate::OwnKey;
use crate::answers::RawAnswer;
use core_secret::PublicKey;
use std::io::{self, BufRead, BufReader, Read, Write};
use tungstenite::client::{IntoClientRequest, client_with_config};
use tungstenite::error::ProtocolError;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tungstenite::{Error, Message, WebSocket};

#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub kind: String,
    pub id: u64,
    pub seq: u64,
    pub last: Option<bool>,
    pub payload: Vec<u8>,
}

impl Frame {
    fn whole(kind: &str, id: u64, payload: Vec<u8>) -> Self {
        Self {
            kind: kind.to_owned(),
            id,
            seq: 0,
            last: None,
            payload,
        }
    }
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn disconnected() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "WebSocket closed")
}

fn wire_error(error: Error) -> io::Error {
    match error {
        Error::Io(e) => e,
        Error::ConnectionClosed
        | Error::AlreadyClosed
        | Error::Protocol(ProtocolError::ResetWithoutClosingHandshake) => disconnected(),
        other => io::Error::new(io::ErrorKind::InvalidData, other),
    }
}

fn upgrade<S: Read + Write>(
    mut stream: S,
    uri: &str,
    origin: Option<&str>,
    key: &OwnKey,
    limit: Option<usize>,
) -> io::Result<WebSocket<S>> {
    // The fixed-size challenge precedes HTTP. No upgrade response can follow
    // this line until we have sent the GET.
    let mut line = Vec::new();
    BufReader::new(&mut stream)
        .take(4096)
        .read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\n") {
        return Err(invalid("incomplete challenge"));
    }
    // Decode into the struct first so duplicate challenge fields cannot be hidden by a Value.
    let challenge: core_people::Challenge =
        serde_json::from_slice(&line).map_err(|_| invalid("invalid challenge"))?;
    let caller = key
        .prove(&serde_json::to_value(challenge)?)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let proof = core_base::hex::encode(&serde_json::to_vec(&caller)?);
    let mut request = uri.into_client_request().map_err(wire_error)?;
    request
        .headers_mut()
        .insert("X-Oneiron-Proof", proof.parse().map_err(io::Error::other)?);
    if let Some(origin) = origin {
        request
            .headers_mut()
            .insert("Origin", origin.parse().map_err(io::Error::other)?);
    }
    let config = WebSocketConfig::default()
        .max_frame_size(limit)
        .max_message_size(limit);
    let (socket, response) = client_with_config(request, stream, Some(config))
        .map_err(|e| io::Error::other(e.to_string()))?;
    // We ask for no extension, so permessage-deflate cannot be agreed. tungstenite leaves it to
    // its caller to refuse a server that answers with one all the same (RFC 6455, 4.1).
    if response.headers().contains_key("Sec-WebSocket-Extensions") {
        return Err(invalid("unrequested WebSocket extension"));
    }
    Ok(socket)
}

/// The only reader and writer of the upgraded stream. Each call borrows it
/// exclusively until the answer is complete or the connection is lost.
pub struct Wire<S = std::net::TcpStream> {
    socket: Option<WebSocket<S>>,
    actor: PublicKey,
    decoded_limit: Option<usize>,
    peer_decoders: Vec<String>,
    inbox: rpc::Inbox,
}

impl<S: Read + Write> Wire<S> {
    pub fn open(stream: S, uri: &str, key: &OwnKey, decoded_limit: usize) -> io::Result<Self> {
        Self::open_with_options(stream, uri, None, key, Some(decoded_limit))
    }

    /// Opens an authenticated WebSocket wire with an optional `Origin` header and an optional
    /// decoded envelope limit (`None` leaves reception uncapped).
    pub fn open_with_options(
        stream: S,
        uri: &str,
        origin: Option<&str>,
        key: &OwnKey,
        decoded_limit: Option<usize>,
    ) -> io::Result<Self> {
        let socket = upgrade(stream, uri, origin, key, decoded_limit)?;
        let mut wire = Self {
            socket: Some(socket),
            actor: key.public(),
            decoded_limit,
            peer_decoders: Vec::new(),
            inbox: rpc::Inbox::with_limit(decoded_limit),
        };
        wire.send(codec::hello()?)?;
        wire.peer_decoders = wire
            .receive()
            .and_then(codec::peer_hello)
            .map_err(|e| wire.fail(e))?;
        Ok(wire)
    }

    pub fn peer_decoders(&self) -> &[String] {
        &self.peer_decoders
    }

    /// Sends one application `ping` envelope and waits for the echoed `ping` payload.
    pub fn ping(&mut self, id: u64, payload: &[u8]) -> io::Result<Vec<u8>> {
        self.send(Frame::whole("ping", id, payload.to_vec()))
            .map_err(|e| self.fail(e))?;
        loop {
            let frame = self.receive().map_err(|e| self.fail(e))?;
            if frame.kind == "ping" && frame.id == id {
                return Ok(frame.payload);
            }
        }
    }

    /// Return the whole response payload. A door refusal is an error, not a disconnect.
    pub fn call(&mut self, key: &OwnKey, id: u64, bytes: &[u8]) -> io::Result<Vec<u8>> {
        rpc::answer(self.request(key, id, bytes)?)
    }

    fn request(&mut self, key: &OwnKey, id: u64, bytes: &[u8]) -> io::Result<Vec<u8>> {
        if self.actor != key.public() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "different WebSocket actor",
            ));
        }
        self.inbox.begin(id)?;
        self.exchange(id, bytes).map_err(|e| self.fail(e))
    }

    fn exchange(&mut self, id: u64, bytes: &[u8]) -> io::Result<Vec<u8>> {
        self.send(Frame::whole("rpc.request", id, bytes.to_vec()))?;
        loop {
            let frame = self.receive()?;
            if let Some((_, answer)) = self.inbox.accept(frame)? {
                return Ok(answer);
            }
        }
    }

    /// Like the Unix raw call, a lost reply is not evidence that the act did not commit.
    pub fn raw_call(
        &mut self,
        key: &OwnKey,
        id: u64,
        call_name: &str,
        bytes: &[u8],
    ) -> io::Result<RawAnswer> {
        if call_name.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty call name",
            ));
        }
        match self.request(key, id, bytes) {
            Ok(line) => rpc::reached(line).map_err(|e| self.fail(e)),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::NotConnected
                ) =>
            {
                Ok(RawAnswer::NotReached {
                    call: call_name.to_owned(),
                })
            }
            Err(e) => Err(e),
        }
    }

    fn send(&mut self, frame: Frame) -> io::Result<()> {
        let socket = self.socket.as_mut().ok_or_else(disconnected)?;
        socket
            .send(Message::binary(frame.encode()?))
            .map_err(wire_error)
    }

    fn receive(&mut self) -> io::Result<Frame> {
        let socket = self.socket.as_mut().ok_or_else(disconnected)?;
        loop {
            match socket.read().map_err(wire_error)? {
                Message::Binary(bytes) => {
                    // The peer may send what our own hello offered, whatever it reads itself.
                    return codec::decode_with_limit(
                        &bytes,
                        &codec::decoders(),
                        self.decoded_limit,
                    );
                }
                Message::Ping(_) | Message::Pong(_) => continue,
                Message::Close(_) => {
                    // Tungstenite queued the matching close when it read the peer's.
                    let _ = socket.flush();
                    return Err(disconnected());
                }
                _ => return Err(invalid("expected a binary WebSocket message")),
            }
        }
    }

    fn fail(&mut self, error: io::Error) -> io::Error {
        self.inbox.closed();
        if error.kind() == io::ErrorKind::InvalidData {
            let _ = self.finish(CloseCode::Protocol);
        } else {
            self.socket = None;
        }
        error
    }

    fn finish(&mut self, code: CloseCode) -> io::Result<()> {
        if let Some(mut socket) = self.socket.take() {
            // WebSocket::close queues the close frame and flushes it before returning.
            socket
                .close(Some(CloseFrame {
                    code,
                    reason: "".into(),
                }))
                .map_err(wire_error)?;
        }
        Ok(())
    }

    pub fn close(&mut self) -> io::Result<()> {
        self.inbox.closed();
        self.finish(CloseCode::Normal)
    }
}
