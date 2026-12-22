//! Binary application envelopes on one admitted WebSocket.
//!
//! The socket reaches [`Wire`] admitted and upgraded: who may connect, the upgrade and the hello
//! are upstream. An envelope ([`Frame`]) is one MessagePack map of `type`, `id`, `seq`, an optional
//! `last` and a binary `payload`, the fields `host_door_client::ws` writes and reads. The kind is
//! carried as the text it is and the payload as opaque bytes: the wire names no verb and maps no
//! Unix method name, what a kind means is the table's. Every envelope goes plain: linking a codec
//! is not advertising one ([`decoders`]), and the decoders a peer advertised ([`Wire::peer`]) are
//! no leave to use one.

mod encode;
mod input;
mod receive;
mod reply;
mod route;
mod write;

use std::io::{self, Read, Write};
use std::num::NonZeroUsize;
use tungstenite::WebSocket;
use write::Tx;

pub use route::{Answer, Complete, Socket};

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
    /// The most bytes one received envelope may hold decoded; a larger one is refused unparsed.
    pub decoded: usize,
    /// The payload size from which an agreed codec would wrap an envelope. No codec can be agreed
    /// yet, so every envelope goes plain whatever its size.
    pub threshold: usize,
    /// The most payload bytes one part of an answer carries ([`Wire::pump`]).
    pub chunk: NonZeroUsize,
}

/// The one reader and writer of an admitted WebSocket, with its connection's bounds and the
/// decoders its peer advertised.
pub struct Wire<S> {
    tx: Tx<S>,
    limits: Limits,
    peer: Vec<String>,
}

impl<S: Read + Write> Wire<S> {
    /// Takes an admitted, upgraded socket and the decoders its peer advertised upstream.
    pub fn new(socket: WebSocket<S>, limits: Limits, peer: Vec<String>) -> Self {
        Self {
            tx: Tx::new(socket),
            limits,
            peer,
        }
    }

    /// The decoders the peer advertised: what it could read, not what it is sent.
    pub fn peer(&self) -> &[String] {
        &self.peer
    }

    /// The next envelope of any kind. Pings and pongs are answered and passed over; a text message
    /// or a malformed envelope is `InvalidData`, a closed connection `UnexpectedEof`.
    pub fn receive(&mut self) -> io::Result<Frame> {
        self.next_frame()?.ok_or_else(closed)
    }

    /// Writes one envelope, every field as it is, as one binary WebSocket message.
    pub fn send(&mut self, frame: &Frame) -> io::Result<()> {
        let packet = self.prepare(frame)?;
        self.tx.write(packet)
    }
}

/// The payload codecs this end reads, for an upstream hello to advertise: none.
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
mod tests {
    use super::*;
    use host_door_client::ws::Frame as ClientFrame;
    use proptest::prelude::*;
    use rmpv::Value;
    use std::collections::BTreeMap;
    use std::os::unix::net::UnixStream;
    use std::thread;
    use std::time::Duration;
    use tungstenite::Message;
    use tungstenite::protocol::Role;

    type Peer = WebSocket<UnixStream>;

    // Two envelopes written by hand from the MessagePack format, not by the encoder under test:
    // different ids, kinds and sequences, one with `last` and one without, payloads that are no
    // UTF-8 and hold a newline.
    const FIRST: &[u8] = b"\x85\xa4type\xabrpc.request\xa2id\x07\xa3seq\x00\xa4last\xc3\
                           \xa7payload\xc4\x04\x00\xff\x0a\x80";
    const SECOND: &[u8] = b"\x84\xa7payload\xc4\x03\xfe\x00\x7f\xa3seq\xcd\x01\x02\
                            \xa2id\xcf\xff\xff\xff\xff\xff\xff\xff\xff\xa4type\xa5event";

    fn limits(decoded: usize, chunk: usize) -> Limits {
        Limits {
            decoded,
            threshold: 1024,
            chunk: NonZeroUsize::new(chunk).unwrap(),
        }
    }

    /// One real Linux socket pair, admitted at both ends: both are made here, so there is no
    /// listener and no authenticator.
    fn pair(limits: Limits, peer: &[&str]) -> (Peer, Wire<UnixStream>) {
        let (client, server) = UnixStream::pair().unwrap();
        for end in [&client, &server] {
            end.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        }
        let peer = peer.iter().map(|name| name.to_string()).collect();
        let server = WebSocket::from_raw_socket(server, Role::Server, None);
        let client = WebSocket::from_raw_socket(client, Role::Client, None);
        (client, Wire::new(server, limits, peer))
    }

    /// An envelope written with rmpv's own values, in another field order than the encoder's.
    fn envelope(kind: &str, id: u64, payload: &[u8]) -> Vec<u8> {
        let fields = vec![
            (Value::from("payload"), Value::Binary(payload.to_vec())),
            (Value::from("type"), Value::from(kind)),
            (Value::from("seq"), Value::from(0)),
            (Value::from("id"), Value::from(id)),
        ];
        let mut bytes = Vec::new();
        rmpv::encode::write_value(&mut bytes, &Value::Map(fields)).unwrap();
        bytes
    }

    /// The next message the client reads, which must be binary, read with rmpv alone into its
    /// fields by name.
    fn returned(client: &mut Peer) -> BTreeMap<String, Value> {
        let message = client.read().unwrap();
        let Message::Binary(bytes) = message else {
            panic!("expected a binary WebSocket message, got {message:?}");
        };
        let mut rest = &bytes[..];
        let Value::Map(entries) = rmpv::decode::read_value(&mut rest).unwrap() else {
            panic!("expected one MessagePack map");
        };
        assert!(rest.is_empty());
        let count = entries.len();
        let fields: BTreeMap<String, Value> = entries
            .into_iter()
            .map(|(name, value)| (name.as_str().unwrap().to_owned(), value))
            .collect();
        assert_eq!(fields.len(), count, "a field given twice");
        fields
    }

    #[test]
    fn ws_server_carry_binary_app_envelopes_public() {
        let (mut client, mut wire) = pair(limits(1024, 64), &[]);
        let server = thread::spawn(move || {
            let first = wire.receive()?;
            let second = wire.receive()?;
            wire.send(&first)?;
            wire.send(&second)?;
            io::Result::Ok((first, second))
        });
        client.send(Message::binary(FIRST)).unwrap();
        client.send(Message::binary(SECOND)).unwrap();

        let first = returned(&mut client);
        assert_eq!(first.len(), 5);
        assert_eq!(first["type"].as_str(), Some("rpc.request"));
        assert_eq!(first["id"].as_u64(), Some(7));
        assert_eq!(first["seq"].as_u64(), Some(0));
        assert_eq!(first["last"], Value::Boolean(true));
        assert_eq!(
            first["payload"],
            Value::Binary(vec![0x00, 0xff, 0x0a, 0x80])
        );
        let second = returned(&mut client);
        assert_eq!(second.len(), 4);
        assert!(!second.contains_key("last"));
        assert_eq!(second["type"].as_str(), Some("event"));
        assert_eq!(second["id"].as_u64(), Some(u64::MAX));
        assert_eq!(second["seq"].as_u64(), Some(258));
        assert_eq!(second["payload"], Value::Binary(vec![0xfe, 0x00, 0x7f]));

        let (first, second) = server.join().unwrap().unwrap();
        let expected = |kind: &str, id, seq, last, payload: &[u8]| Frame {
            kind: kind.into(),
            id,
            seq,
            last,
            payload: payload.to_vec(),
        };
        assert_eq!(
            first,
            expected("rpc.request", 7, 0, Some(true), &[0x00, 0xff, 0x0a, 0x80])
        );
        assert_eq!(
            second,
            expected("event", u64::MAX, 258, None, &[0xfe, 0x00, 0x7f])
        );
    }

    #[test]
    fn a_call_is_answered_in_parts_under_its_id_and_nothing_else_reaches_the_route() {
        let (mut client, mut wire) = pair(limits(1024, 3), &[]);
        let server = thread::spawn(move || {
            let mut calls = Vec::new();
            wire.pump(|call| {
                calls.push(call.id);
                Ok(call.payload.iter().rev().copied().collect())
            })?;
            io::Result::Ok(calls)
        });
        client.send(Message::Ping(vec![5].into())).unwrap();
        client
            .send(Message::binary(envelope("event", 40, b"not a call")))
            .unwrap();
        client
            .send(Message::binary(envelope("rpc.request", 41, b"abcdefg")))
            .unwrap();
        client
            .send(Message::binary(envelope("rpc.request", 42, b"")))
            .unwrap();

        assert_eq!(client.read().unwrap(), Message::Pong(vec![5].into()));
        let parts: [(u64, &[u8], bool); 3] =
            [(0, b"gfe", false), (1, b"dcb", false), (2, b"a", true)];
        for (seq, part, last) in parts {
            let answer = returned(&mut client);
            assert_eq!(answer["type"].as_str(), Some("rpc.response"));
            assert_eq!(answer["id"].as_u64(), Some(41));
            assert_eq!(answer["seq"].as_u64(), Some(seq));
            assert_eq!(answer["last"], Value::Boolean(last));
            assert_eq!(answer["payload"], Value::Binary(part.to_vec()));
        }
        let empty = returned(&mut client);
        assert_eq!(empty["id"].as_u64(), Some(42));
        assert_eq!(empty["seq"].as_u64(), Some(0));
        assert_eq!(empty["last"], Value::Boolean(true));
        assert_eq!(empty["payload"], Value::Binary(Vec::new()));

        client.close(None).unwrap();
        assert!(matches!(client.read().unwrap(), Message::Close(_)));
        assert_eq!(server.join().unwrap().unwrap(), [41, 42]);
    }

    #[test]
    fn text_and_ambiguous_envelopes_are_refused_before_any_route() {
        let mut trailing = envelope("rpc.request", 4, b"");
        trailing.push(0xc0);
        let refused = [
            b"\x85\xa4type\xa1a\xa2id\x04\xa3seq\x00\xa2id\x05\xa7payload\xc4\x00".to_vec(),
            b"\x85\xa4type\xa1a\xa2id\x04\xa3seq\x00\xa5codec\xa4zstd\xa7payload\xc4\x00".to_vec(),
            b"\x84\xa4type\xa1a\xa2id\x04\xa3seq\x00\xa7payload\xa1x".to_vec(),
            b"\x85\xa4type\xa1a\xa2id\x04\xa3seq\x00\xa4last\xc0\xa7payload\xc4\x00".to_vec(),
            b"\x84\xa4type\xa1a\xa2id\x04\xa3seq\xff\xa7payload\xc4\x00".to_vec(),
            b"\x84\xa4type\xc4\x01a\xa2id\x04\xa3seq\x00\xa7payload\xc4\x00".to_vec(),
            b"\x83\xa4type\xa1a\xa3seq\x00\xa7payload\xc4\x00".to_vec(),
            b"\x94\xa1a\x04\x00\xc4\x00".to_vec(),
            trailing,
            vec![0xc1],
        ];
        let messages = refused.into_iter().map(Message::binary);
        for message in messages.chain([Message::text("{}")]) {
            let (mut client, mut wire) = pair(limits(1024, 64), &[]);
            client.send(message).unwrap();
            let error = wire.pump(|_| panic!("not a call")).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn an_envelope_over_the_decoded_limit_is_refused_and_one_at_it_is_read() {
        let bytes = envelope("rpc.request", 9, &[7; 32]);
        let (mut client, mut wire) = pair(limits(bytes.len() - 1, 64), &[]);
        client.send(Message::binary(bytes.clone())).unwrap();
        assert_eq!(
            wire.receive().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );

        let (mut client, mut wire) = pair(limits(bytes.len(), 64), &[]);
        client.send(Message::binary(bytes)).unwrap();
        assert_eq!(wire.receive().unwrap().payload, [7; 32]);
    }

    // Named before a codec could be agreed. A peer's decoders are still kept and this end still
    // advertises none, but a peer that reads zstd now gets an envelope at the threshold wrapped;
    // one below it, or to a peer that advertised nothing, still goes plain.
    #[test]
    fn a_peers_decoders_are_kept_and_every_envelope_still_goes_plain() {
        assert!(decoders().is_empty());
        let (mut client, mut wire) = pair(limits(1024, 64), &["zstd"]);
        assert_eq!(wire.peer(), ["zstd"]);
        let frame = Frame {
            kind: "event".into(),
            id: 1,
            seq: 2,
            last: Some(false),
            payload: vec![0; 4096],
        };
        wire.send(&frame).unwrap();
        let Message::Binary(message) = client.read().unwrap() else {
            panic!("expected a binary WebSocket message");
        };
        let mut rest = &message[..];
        let Value::Map(wrapper) = rmpv::decode::read_value(&mut rest).unwrap() else {
            panic!("expected one MessagePack map");
        };
        assert!(rest.is_empty());
        let [(codec, name), (payload, Value::Binary(compressed))] = &wrapper[..] else {
            panic!("expected a codec wrapper, got {wrapper:?}");
        };
        assert_eq!(codec.as_str(), Some("codec"));
        assert_eq!(name.as_str(), Some("zstd"));
        assert_eq!(payload.as_str(), Some("payload"));
        // Decompressed here and read by the door client, not by this end.
        let plain = zstd::decode_all(&compressed[..]).unwrap();
        let theirs = ClientFrame {
            kind: frame.kind.clone(),
            id: frame.id,
            seq: frame.seq,
            last: frame.last,
            payload: frame.payload.clone(),
        };
        assert_eq!(ClientFrame::decode(&plain).unwrap(), theirs);
        assert_eq!(plain, theirs.encode().unwrap());
        assert!(message.len() < plain.len());

        let (mut other, mut unagreed) = pair(limits(1024, 64), &[]);
        unagreed.send(&frame).unwrap();
        let sent = returned(&mut other);
        assert_eq!(sent.len(), 5);
        assert_eq!(sent["payload"], Value::Binary(vec![0; 4096]));

        let below = Frame {
            payload: vec![0; 512],
            ..frame
        };
        wire.send(&below).unwrap();
        let sent = returned(&mut client);
        assert_eq!(sent.len(), 5);
        assert_eq!(sent["payload"], Value::Binary(vec![0; 512]));
        client.close(None).unwrap();
        assert_eq!(
            wire.receive().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    fn frames() -> impl Strategy<Value = Frame> {
        let payload = proptest::collection::vec(any::<u8>(), 0..48);
        (
            ".{0,12}",
            any::<u64>(),
            any::<u64>(),
            any::<Option<bool>>(),
            payload,
        )
            .prop_map(|(kind, id, seq, last, payload)| Frame {
                kind,
                id,
                seq,
                last,
                payload,
            })
    }

    proptest! {
        // Every field crosses as it is, an absent `last` too, between this end and the door client.
        #[test]
        fn any_envelope_crosses_both_ways_between_this_end_and_the_door_client(frame in frames()) {
            let stream = io::Cursor::new(Vec::new());
            let socket = WebSocket::from_raw_socket(stream, Role::Server, None);
            let wire = Wire::new(socket, limits(1 << 20, 64), Vec::new());
            let ours = wire.prepare(&frame).unwrap().into_bytes();
            prop_assert_eq!(wire.decode(&ours).unwrap(), frame.clone());
            let theirs = ClientFrame {
                kind: frame.kind.clone(),
                id: frame.id,
                seq: frame.seq,
                last: frame.last,
                payload: frame.payload.clone(),
            };
            let their_bytes = theirs.encode().unwrap();
            prop_assert_eq!(ClientFrame::decode(&ours).unwrap(), theirs);
            prop_assert_eq!(wire.decode(&their_bytes).unwrap(), frame);
        }
    }
}
