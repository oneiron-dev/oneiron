//! Binary application envelopes on one admitted WebSocket.
//!
//! The socket reaches [`Wire`] admitted and upgraded: who may connect, the upgrade and the hello
//! are upstream. An envelope ([`Frame`]) is one MessagePack map of `type`, `id`, `seq`, an optional
//! `last` and a binary `payload`, the fields `host_door_client::ws` writes and reads. The kind is
//! carried as the text it is and the payload as opaque bytes: the wire names no verb and maps no
//! Unix method name, what a kind means is the table's. An envelope crosses plain, or in a codec
//! that both ends advertised ([`decoders`], [`Wire::peer`]).

mod encode;
mod input;
mod receive;
mod reply;
mod route;
mod sub;
pub mod upgrade;
mod write;

pub use upgrade::Admitted;

use input::Rx;
use rmpv::ValueRef;
use std::io::{self, Read, Write};
use std::num::NonZeroUsize;
use tungstenite::WebSocket;
use tungstenite::protocol::{Role, WebSocketConfig};
use write::Tx;

pub use route::{Answer, Complete, Socket};
pub use sub::{DoorHandler, Sink, SubBatchEntry, SubRegistrar};

/// One application envelope. An absent `last` is not an explicit `false`: each crosses as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// The envelope's `type`, as the text it is.
    pub kind: String,
    pub id: u64,
    pub seq: u64,
    pub last: Option<bool>,
    /// Opaque bytes, never read as text.
    pub payload: Vec<u8>,
}

/// The bounds of one connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes one received envelope may hold decoded; `None` leaves reception uncapped.
    /// When set, a larger envelope is refused unparsed.
    pub decoded: Option<usize>,
    /// The size of a whole plain envelope from which an agreed codec wraps it to be sent, when the
    /// wrapper is smaller.
    pub threshold: usize,
    /// The most payload bytes one part of an answer carries ([`Wire::pump`]).
    pub chunk: NonZeroUsize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            decoded: None,
            threshold: 16 * 1024,
            chunk: NonZeroUsize::new(64 * 1024).expect("non-zero chunk"),
        }
    }
}

/// The one reader and writer of an admitted WebSocket, with its connection's bounds and the
/// decoders its peer advertised.
pub struct Wire<S> {
    tx: Tx<S>,
    rx: Rx,
    limits: Limits,
    peer: Vec<String>,
}

impl<S: Read + Write> Wire<S> {
    /// Takes an admitted, upgraded socket and the decoders its peer advertised upstream.
    ///
    /// Expects an unbuffered `WebSocket` (such as one built with [`WebSocket::from_raw_socket`])
    /// whose internal read buffer holds no unread post-upgrade bytes. Upgraded or pre-buffered
    /// streams must use [`upgrade::accept`] or [`Wire::from_buffered`] so pipelined bytes are
    /// preserved.
    pub fn new(socket: WebSocket<S>, limits: Limits, peer: Vec<String>) -> Self {
        Self {
            tx: Tx::new(socket),
            rx: Rx::new(),
            limits,
            peer,
        }
    }

    /// Wraps an upgraded `stream` together with any post-upgrade `pre_buffered` bytes already read
    /// from it, draining `pre_buffered` before reading further bytes from `stream`.
    pub fn from_buffered(
        stream: S,
        config: WebSocketConfig,
        pre_buffered: Vec<u8>,
        limits: Limits,
        peer: Vec<String>,
    ) -> Self {
        let socket = WebSocket::from_raw_socket(stream, Role::Server, Some(config));
        Self {
            tx: Tx::new(socket),
            rx: Rx::with_buffered(pre_buffered),
            limits,
            peer,
        }
    }

    /// The decoders the peer advertised: what it could read, not what it is sent.
    pub fn peer(&self) -> &[String] {
        &self.peer
    }

    /// Borrows the underlying transport stream.
    pub fn stream(&self) -> &S {
        self.tx.socket.get_ref()
    }

    /// Extracts the underlying stream, any pipelined post-upgrade plaintext bytes, and the
    /// WebSocket config for a freshly upgraded server peer link.
    pub(crate) fn into_peer_parts(self) -> (S, Vec<u8>, WebSocketConfig) {
        let config = WebSocketConfig::default()
            .max_frame_size(self.limits.decoded)
            .max_message_size(self.limits.decoded);
        let buffered = self.rx.into_buffered();
        let stream = self.tx.socket.into_inner();
        (stream, buffered, config)
    }

    /// Exchanges the initial `hello` envelopes on an upgraded socket: receives the peer's
    /// advertised decoder list, records it on this wire, and replies with [`decoders`].
    pub fn handshake_hello(&mut self) -> io::Result<()> {
        let frame = self.receive()?;
        if frame.kind != "hello" || frame.id != 0 || frame.seq != 0 || frame.last.is_some() {
            return Err(invalid("expected a peer hello"));
        }
        let mut rest = frame.payload.as_slice();
        let value = rmpv::decode::read_value_ref_with_max_depth(&mut rest, 5)
            .map_err(|_| invalid("invalid MessagePack peer hello"))?;
        if !rest.is_empty() {
            return Err(invalid("bytes after the peer hello"));
        }
        let ValueRef::Array(items) = value else {
            return Err(invalid("expected a peer decoder list"));
        };
        let mut peer = Vec::with_capacity(items.len());
        for item in items {
            let ValueRef::String(name) = item else {
                return Err(invalid("peer decoder name not text"));
            };
            let name = name
                .into_str()
                .ok_or_else(|| invalid("peer decoder name not UTF-8"))?;
            peer.push(name.to_owned());
        }
        self.peer = peer;
        let ours: Vec<ValueRef<'_>> = decoders()
            .iter()
            .map(|&name| ValueRef::from(name))
            .collect();
        let mut payload = Vec::new();
        rmpv::encode::write_value_ref(&mut payload, &ValueRef::Array(ours))
            .map_err(io::Error::other)?;
        self.send(&Frame {
            kind: "hello".to_owned(),
            id: 0,
            seq: 0,
            last: None,
            payload,
        })
    }

    /// The next envelope of any kind. Pings and pongs are answered and passed over; a text message
    /// or a malformed envelope is `InvalidData` and closes the connection with a protocol error
    /// (1002), a closed connection is `UnexpectedEof`.
    pub fn receive(&mut self) -> io::Result<Frame> {
        self.next_frame()?.ok_or_else(closed)
    }

    /// Writes one envelope, every field as it is, as one binary WebSocket message.
    pub fn send(&mut self, frame: &Frame) -> io::Result<()> {
        let packet = self.prepare(frame)?;
        self.tx.write(packet)
    }
}

/// The payload codecs this end reads, for an upstream hello to advertise: zstd.
pub fn decoders() -> &'static [&'static str] {
    receive::decoders()
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "WebSocket closed")
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use host_door_client::ws::Frame as ClientFrame;
    use rmpv::Value;
    use std::os::unix::net::UnixStream;
    use std::thread;
    use std::time::Duration;
    use tungstenite::Message;
    use tungstenite::protocol::{Role, WebSocketConfig};

    pub(crate) type Peer = WebSocket<UnixStream>;

    /// The compressed bytes when `message` is one map of exactly `codec`, naming zstd, and a binary
    /// `payload`, read with rmpv alone. `None`: another map, so no codec wraps it.
    pub(super) fn wrapped(message: &[u8]) -> Option<Vec<u8>> {
        let mut rest = message;
        let Value::Map(entries) = rmpv::decode::read_value(&mut rest).unwrap() else {
            panic!("expected one MessagePack map");
        };
        assert!(rest.is_empty());
        let [(codec, name), (payload, Value::Binary(bytes))] = &entries[..] else {
            return None;
        };
        assert_eq!(codec.as_str(), Some("codec"));
        assert_eq!(name.as_str(), Some("zstd"));
        assert_eq!(payload.as_str(), Some("payload"));
        Some(bytes.clone())
    }

    pub(crate) fn theirs(frame: &Frame) -> ClientFrame {
        ClientFrame {
            kind: frame.kind.clone(),
            id: frame.id,
            seq: frame.seq,
            last: frame.last,
            payload: frame.payload.clone(),
        }
    }

    pub(crate) fn envelope(kind: &str, id: u64, bytes: &[u8]) -> Vec<u8> {
        theirs(&frame(kind, id, 0, None, bytes)).encode().unwrap()
    }

    pub(crate) fn send<S: Read + Write>(
        peer: &mut WebSocket<S>,
        kind: &str,
        id: u64,
        bytes: &[u8],
    ) {
        peer.send(Message::binary(envelope(kind, id, bytes)))
            .unwrap();
    }

    pub(crate) fn receive<S: Read + Write>(peer: &mut WebSocket<S>) -> ClientFrame {
        let Message::Binary(bytes) = peer.read().unwrap() else {
            panic!("expected binary frame")
        };
        ClientFrame::decode(&bytes).unwrap()
    }

    pub(crate) fn read_whole<S: Read + Write>(peer: &mut WebSocket<S>) -> ClientFrame {
        let mut answer = receive(peer);
        assert_eq!(answer.seq, 0);
        let mut seq = 1;
        while answer.last == Some(false) {
            let part = receive(peer);
            assert_eq!(part.seq, seq);
            assert_eq!(part.kind, answer.kind);
            assert_eq!(part.id, answer.id);
            answer.payload.extend(part.payload);
            answer.last = part.last;
            seq += 1;
        }
        assert_eq!(answer.last, Some(true));
        answer
    }

    pub(crate) fn pair_with(limits: Limits, peer: &[&str]) -> (Peer, Wire<UnixStream>) {
        let (client, server) = UnixStream::pair().unwrap();
        for end in [&client, &server] {
            end.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            end.set_write_timeout(Some(Duration::from_secs(10)))
                .unwrap();
        }
        let config = WebSocketConfig::default()
            .max_frame_size(limits.decoded)
            .max_message_size(limits.decoded);
        let server = WebSocket::from_raw_socket(server, Role::Server, Some(config));
        let peer = peer.iter().map(|name| name.to_string()).collect();
        (
            WebSocket::from_raw_socket(client, Role::Client, None),
            Wire::new(server, limits, peer),
        )
    }

    pub(crate) fn pair(decoded: usize, chunk: usize, peer: &[&str]) -> (Peer, Wire<UnixStream>) {
        let limits = Limits {
            decoded: Some(decoded),
            threshold: 1024,
            chunk: NonZeroUsize::new(chunk).unwrap(),
        };
        pair_with(limits, peer)
    }

    pub(super) fn frame(
        kind: &str,
        id: u64,
        seq: u64,
        last: Option<bool>,
        payload: &[u8],
    ) -> Frame {
        Frame {
            kind: kind.into(),
            id,
            seq,
            last,
            payload: payload.to_vec(),
        }
    }

    /// An envelope written with rmpv's own values, in another field order than the encoder's.
    fn written(frame: &Frame) -> Vec<u8> {
        let mut fields = vec![
            ("payload", Value::Binary(frame.payload.clone())),
            ("type", frame.kind.as_str().into()),
            ("seq", frame.seq.into()),
            ("id", frame.id.into()),
        ];
        fields.extend(frame.last.map(|last| ("last", last.into())));
        let fields = fields
            .into_iter()
            .map(|(name, value)| (Value::from(name), value));
        let mut bytes = Vec::new();
        rmpv::encode::write_value(&mut bytes, &Value::Map(fields.collect())).unwrap();
        bytes
    }

    /// The next message the client reads, read with rmpv alone: every field once, and no other.
    fn returned(client: &mut WebSocket<UnixStream>) -> Frame {
        let Message::Binary(bytes) = client.read().unwrap() else {
            panic!("a binary message")
        };
        let Value::Map(fields) = rmpv::decode::read_value(&mut &bytes[..]).unwrap() else {
            panic!("one map")
        };
        let of = |name: &str| {
            fields
                .iter()
                .find(|(field, _)| field.as_str() == Some(name))
                .map(|(_, value)| value)
        };
        let last = of("last").map(|last| last.as_bool().unwrap());
        assert_eq!(fields.len(), 4 + usize::from(last.is_some()));
        let number = |name| of(name).unwrap().as_u64().unwrap();
        frame(
            of("type").unwrap().as_str().unwrap(),
            number("id"),
            number("seq"),
            last,
            of("payload").unwrap().as_slice().unwrap(),
        )
    }

    /// Every field crosses as it is, an absent `last` too, between this end, the format as another library writes it, and
    /// the door client. A peer's decoders are kept, and to a peer that named none every envelope goes plain.
    #[test]
    fn ws_server_carry_binary_app_envelopes_public() {
        let (mut client, mut wire) = pair(1 << 16, 64, &[]);
        for frame in [
            frame("rpc.request", 7, 0, Some(true), &[0x00, 0xff, 0x0a, 0x80]),
            frame("event", u64::MAX, 258, None, &[0xfe, 0x00, 0x7f]),
            frame("\u{e9}", 1, u64::MAX, Some(false), &[0; 4096]),
        ] {
            client.send(Message::binary(written(&frame))).unwrap();
            assert_eq!(wire.receive().unwrap(), frame);
            wire.send(&frame).unwrap();
            assert_eq!(returned(&mut client), frame);

            let other = theirs(&frame);
            client
                .send(Message::binary(other.encode().unwrap()))
                .unwrap();
            assert_eq!(wire.receive().unwrap(), frame);
            wire.send(&frame).unwrap();
            assert_eq!(receive(&mut client), other);
        }
        client.close(None).unwrap();
        assert_eq!(
            wire.receive().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    /// A call is answered in parts under its id, in the order of the calls; nothing that is no call reaches the route.
    #[test]
    fn a_call_is_answered_in_parts_under_its_id_and_nothing_else_reaches_the_route() {
        let (mut client, mut wire) = pair(1024, 3, &[]);
        let server = thread::spawn(move || {
            let mut calls = Vec::new();
            wire.pump(|call| {
                calls.push(call.id);
                Ok(call.payload.iter().rev().copied().collect())
            })
            .unwrap();
            calls
        });
        client.send(Message::Ping(vec![5].into())).unwrap();
        for (kind, id, payload) in [
            ("event", 40, "not a call"),
            ("rpc.request", 41, "abcdefg"),
            ("rpc.request", 42, ""),
        ] {
            let call = frame(kind, id, 0, None, payload.as_bytes());
            client.send(Message::binary(written(&call))).unwrap();
        }
        assert_eq!(client.read().unwrap(), Message::Pong(vec![5].into()));
        for (id, seq, part, last) in [
            (41, 0, "gfe", false),
            (41, 1, "dcb", false),
            (41, 2, "a", true),
            (42, 0, "", true),
        ] {
            assert_eq!(
                returned(&mut client),
                frame("rpc.response", id, seq, Some(last), part.as_bytes())
            );
        }
        client.close(None).unwrap();
        assert!(matches!(client.read().unwrap(), Message::Close(_)));
        assert_eq!(server.join().unwrap(), [41, 42]);
    }

    /// A text, an envelope over the limit, and one that can be read in two ways or lacks a field, are refused before any
    /// route.
    #[test]
    fn text_and_ambiguous_envelopes_are_refused_before_any_route() {
        let good = written(&frame("rpc.request", 4, 0, None, b""));
        let refused: [&[u8]; 10] = [
            b"\x85\xa4type\xa1a\xa2id\x04\xa3seq\x00\xa2id\x05\xa7payload\xc4\x00",
            b"\x85\xa4type\xa1a\xa2id\x04\xa3seq\x00\xa5codec\xa4zstd\xa7payload\xc4\x00",
            b"\x84\xa4type\xa1a\xa2id\x04\xa3seq\x00\xa7payload\xa1x",
            b"\x85\xa4type\xa1a\xa2id\x04\xa3seq\x00\xa4last\xc0\xa7payload\xc4\x00",
            b"\x84\xa4type\xa1a\xa2id\x04\xa3seq\xff\xa7payload\xc4\x00",
            b"\x84\xa4type\xc4\x01a\xa2id\x04\xa3seq\x00\xa7payload\xc4\x00",
            b"\x83\xa4type\xa1a\xa3seq\x00\xa7payload\xc4\x00",
            b"\x94\xa1a\x04\x00\xc4\x00",
            &[&good[..], b"\xc0"].concat(),
            b"\xc1",
        ];
        let messages = refused
            .map(|bytes| (1024, Message::binary(bytes.to_vec())))
            .into_iter();
        for (limit, message) in messages.chain([
            (1024, Message::text("{}")),
            (good.len() - 1, Message::binary(good.clone())),
        ]) {
            let (mut client, mut wire) = pair(limit, 64, &[]);
            client.send(message).unwrap();
            let error = wire.pump(|_| panic!("not a call")).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
        let (mut client, mut wire) = pair(good.len(), 64, &[]);
        client.send(Message::binary(good)).unwrap();
        assert_eq!(wire.receive().unwrap().id, 4);
    }

    #[test]
    fn no_decoded_limit_accepts_over_4_mib_and_never_reserves_peer_named_length() {
        let default = Limits::default();
        assert_eq!(default.decoded, None);

        let large_payload = vec![0x5au8; (4 << 20) + 1024];
        let large_bytes = written(&frame("rpc.request", 17, 0, None, &large_payload));
        let (mut client, mut wire) = pair_with(default, &[]);
        let reader = thread::spawn(move || wire.receive());
        client.send(Message::binary(large_bytes)).unwrap();
        let received = reader.join().unwrap().unwrap();
        assert_eq!(received.id, 17);
        assert_eq!(received.payload, large_payload);

        // RFC 6455 lengths use 63 bits. Exercise both input paths without allocating the declared length.
        for (len, why) in [
            (1u64 << 50, io::ErrorKind::UnexpectedEof),
            (u64::MAX, io::ErrorKind::InvalidData),
        ] {
            let mut header = vec![0x82, 0xff];
            header.extend_from_slice(&len.to_be_bytes());
            header.extend_from_slice(&[0x11, 0x22, 0x33, 0x44]);
            let (client, mut wire) = pair_with(default, &[]);
            let mut raw = client.into_inner();
            raw.write_all(&header).unwrap();
            drop(raw);
            assert_eq!(wire.receive().unwrap_err().kind(), why);
            let mut buffered = Wire::from_buffered(
                io::Cursor::new(Vec::new()),
                WebSocketConfig::default(),
                header,
                default,
                vec![],
            );
            assert_eq!(buffered.receive().unwrap_err().kind(), why);
        }
        for bogus in [
            vec![0xdf, 0xff, 0xff, 0xff, 0xff], // map32 of u32::MAX entries
            vec![0xc6, 0xff, 0xff, 0xff, 0xff], // bin32 of u32::MAX bytes
        ] {
            let (mut client, mut wire) = pair_with(default, &[]);
            client.send(Message::binary(bogus)).unwrap();
            assert_eq!(
                wire.receive().unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn handshake_hello_records_peer_decoders_and_sends_server_hello() {
        let (mut client, mut wire) = pair_with(Limits::default(), &[]);
        let mut offer = Vec::new();
        rmpv::encode::write_value(&mut offer, &Value::Array(vec!["zstd".into()])).unwrap();
        client
            .send(Message::binary(written(&frame(
                "hello", 0, 0, None, &offer,
            ))))
            .unwrap();
        wire.handshake_hello().unwrap();
        assert_eq!(wire.peer(), ["zstd"]);
        let reply = returned(&mut client);
        let mut expected_ours = Vec::new();
        rmpv::encode::write_value(
            &mut expected_ours,
            &Value::Array(decoders().iter().map(|&name| name.into()).collect()),
        )
        .unwrap();
        assert_eq!(reply, frame("hello", 0, 0, None, &expected_ours));

        // Non-hello frames and malformed payloads are refused as InvalidData.
        for bad in [
            frame("rpc.request", 0, 0, None, &offer),
            frame("hello", 1, 0, None, &offer),
            frame("hello", 0, 0, Some(true), &offer),
            frame("hello", 0, 0, None, &[0x80]), // map instead of array
        ] {
            let (mut client, mut wire) = pair_with(Limits::default(), &[]);
            client.send(Message::binary(written(&bad))).unwrap();
            assert_eq!(
                wire.handshake_hello().unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    pub(super) fn masked(message: Vec<u8>) -> Vec<u8> {
        let mut client =
            WebSocket::from_raw_socket(io::Cursor::new(Vec::new()), Role::Client, None);
        client.send(Message::binary(message)).unwrap();
        client.into_inner().into_inner()
    }

    #[test]
    fn from_buffered_drains_pre_buffered_frames_then_reads_stream() {
        let first = frame("rpc.request", 21, 0, None, b"from-pre-buffered");
        let second = frame("rpc.request", 22, 0, Some(true), b"split-across-boundary");
        let third = frame("rpc.request", 23, 1, Some(false), b"from-underlying-stream");

        let first_raw = masked(written(&first));
        let second_raw = masked(written(&second));
        let split = 5;
        let mut pre_buffered = first_raw;
        pre_buffered.extend_from_slice(&second_raw[..split]);

        let (mut raw_client, server) = UnixStream::pair().unwrap();
        for end in [&raw_client, &server] {
            end.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        }
        let limits = Limits::default();
        let config = WebSocketConfig::default()
            .max_frame_size(limits.decoded)
            .max_message_size(limits.decoded);
        let mut wire = Wire::from_buffered(server, config, pre_buffered, limits, Vec::new());

        // First frame is read directly from `pre_buffered` before anything is written to the stream.
        assert_eq!(wire.receive().unwrap(), first);

        // Remaining bytes of `second` followed by `third` come from the underlying stream.
        raw_client.write_all(&second_raw[split..]).unwrap();
        let mut client = WebSocket::from_raw_socket(raw_client, Role::Client, None);
        client.send(Message::binary(written(&third))).unwrap();

        assert_eq!(wire.receive().unwrap(), second);
        assert_eq!(wire.receive().unwrap(), third);

        client.close(None).unwrap();
        assert_eq!(
            wire.receive().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );

        // Every byte split across `pre_buffered` and the stream reassembles identically.
        for cut in 0..=second_raw.len() {
            let stream = io::Cursor::new(second_raw[cut..].to_vec());
            let mut split_wire = Wire::from_buffered(
                stream,
                config,
                second_raw[..cut].to_vec(),
                limits,
                Vec::new(),
            );
            assert_eq!(split_wire.receive().unwrap(), second);
        }
    }
}
