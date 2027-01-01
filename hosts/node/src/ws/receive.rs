//! MessagePack to envelopes: one flat map, each field once, nothing before, after or beside it.
//!
//! An envelope comes plain or in a wrapper, a flat map too: its `codec` and, as the `payload`, the
//! whole envelope as one zstd frame. A wrapper is read only from a peer that advertised zstd, and
//! holds a plain envelope, never another wrapper. The connection's decoded limit counts the bytes
//! of the envelope itself, however few the wrapper took.

use super::{Frame, Wire, invalid};
use rmpv::ValueRef;
use std::io::{self, Read};
use zstd::stream::read::Decoder;

/// The envelope's fields, in the order of the slots `unpack` takes.
const FIELDS: [&str; 5] = ["type", "id", "seq", "last", "payload"];

/// The wrapper's field that no envelope has.
const CODEC: &str = "codec";

/// The one payload codec this end reads.
const ZSTD: &str = "zstd";

/// The entries of one map, as they came.
type Entries<'a> = Vec<(ValueRef<'a>, ValueRef<'a>)>;

/// The payload codecs this end reads: zstd, one frame around one whole envelope.
pub(super) fn decoders() -> &'static [&'static str] {
    &[ZSTD]
}

impl<S> Wire<S> {
    /// Reads one envelope of at most the connection's decoded limit (when one is set), out of its
    /// wrapper when the peer agreed on zstd: neither the message nor the envelope in it may be
    /// over the limit. Every error is `InvalidData`, which closes the connection: anything but one
    /// map of the envelope's fields, a field twice or of another type, bytes after the map, a
    /// wrapper not agreed on or around anything but one envelope.
    pub(super) fn decode(&self, bytes: &[u8]) -> io::Result<Frame> {
        let limit = self.limits.decoded;
        if let Some(limit) = limit
            && bytes.len() > limit
        {
            return Err(invalid("app envelope over the decoded limit"));
        }
        let map = entries(bytes)?;
        if !map.iter().any(|(name, _)| is(name, CODEC)) {
            return unpack(map);
        }
        if !self.peer.iter().any(|codec| codec == ZSTD) {
            return Err(invalid("app envelope in a codec not agreed on"));
        }
        // `unpack` knows no `codec`: a wrapper inside the wrapper is refused there.
        unpack(entries(&expand(compressed(map)?, limit)?)?)
    }
}

/// The entries of the one map that `bytes` are.
fn entries(bytes: &[u8]) -> io::Result<Entries<'_>> {
    let mut rest = bytes;
    // A flat map: rmpv counts the map, its entries and the steps down to a string's bytes.
    let value = rmpv::decode::read_value_ref_with_max_depth(&mut rest, 5)
        .map_err(|_| invalid("invalid MessagePack app envelope"))?;
    match value {
        ValueRef::Map(entries) if rest.is_empty() => Ok(entries),
        ValueRef::Map(_) => Err(invalid("bytes after the app envelope")),
        _ => Err(invalid("an app envelope is a map")),
    }
}

/// The zstd frame in the entries of a wrapper.
fn compressed(entries: Entries<'_>) -> io::Result<&[u8]> {
    let [codec, payload] = slots(entries, [CODEC, "payload"])?;
    match (codec, payload) {
        (Some(codec), Some(ValueRef::Binary(frame))) if is(&codec, ZSTD) => Ok(frame),
        _ => Err(invalid("app envelope wrapper not zstd bytes")),
    }
}

/// What the one zstd frame `frame` holds, at most `limit` bytes of it when a limit is set. It is
/// decoded as a stream and dropped at the first byte over the limit. No length it claims is
/// believed: the room grows with what came out, and a frame that asks for a larger window than
/// [`window_log`] is refused.
fn expand(frame: &[u8], limit: Option<usize>) -> io::Result<Vec<u8>> {
    let malformed = |_| invalid("malformed zstd app envelope");
    let decoder = Decoder::with_buffer(frame).map_err(malformed)?;
    let mut decoder = decoder.single_frame();
    decoder
        .window_log_max(window_log(limit.unwrap_or(usize::MAX)))
        .map_err(malformed)?;
    let mut envelope = Vec::new();
    let rest = match limit {
        Some(limit) => {
            // The one byte more tells an envelope over the limit from one at it.
            let mut bounded = decoder.take((limit as u64).saturating_add(1));
            bounded.read_to_end(&mut envelope).map_err(malformed)?;
            if envelope.len() > limit {
                return Err(invalid("app envelope over the decoded limit"));
            }
            bounded.into_inner().finish()
        }
        None => {
            decoder.read_to_end(&mut envelope).map_err(malformed)?;
            decoder.finish()
        }
    };
    if !rest.is_empty() {
        return Err(invalid("bytes after the zstd app envelope"));
    }
    Ok(envelope)
}

/// The largest window a frame may ask for, as a power of two. One that names its length needs no
/// more than the limit. One that does not gets the 8 MiB every zstd decoder should grant (RFC
/// 8878, 3.1.1.1.2), whatever the limit, and none gets more than the 128 MiB zstd itself grants.
fn window_log(limit: usize) -> u32 {
    (usize::BITS - limit.saturating_sub(1).leading_zeros()).clamp(23, 27)
}

fn unpack(entries: Entries<'_>) -> io::Result<Frame> {
    let [kind, id, seq, last, payload] = slots(entries, FIELDS)?;
    Ok(Frame {
        kind: text(kind)?,
        id: number(id)?,
        seq: number(seq)?,
        last: flag(last)?,
        payload: binary(payload)?,
    })
}

/// The value of each entry in the slot its name has in `fields`: no other name, and none twice.
fn slots<'a, const N: usize>(
    entries: Entries<'a>,
    fields: [&str; N],
) -> io::Result<[Option<ValueRef<'a>>; N]> {
    let mut slots = [const { None }; N];
    for (name, value) in entries {
        if slots[slot(&name, &fields)?].replace(value).is_some() {
            return Err(invalid("app envelope field given twice"));
        }
    }
    Ok(slots)
}

fn slot(name: &ValueRef<'_>, fields: &[&str]) -> io::Result<usize> {
    let ValueRef::String(name) = name else {
        return Err(invalid("app envelope field name not text"));
    };
    let known = fields.iter().position(|field| name.as_str() == Some(field));
    known.ok_or_else(|| invalid("unknown app envelope field"))
}

fn is(value: &ValueRef<'_>, text: &str) -> bool {
    matches!(value, ValueRef::String(value) if value.as_str() == Some(text))
}

fn text(value: Option<ValueRef<'_>>) -> io::Result<String> {
    match value {
        Some(ValueRef::String(text)) => text
            .into_str()
            .map(str::to_owned)
            .ok_or_else(|| invalid("app envelope type not UTF-8")),
        _ => Err(invalid("app envelope type missing or not text")),
    }
}

fn number(value: Option<ValueRef<'_>>) -> io::Result<u64> {
    let number = value.as_ref().and_then(ValueRef::as_u64);
    number.ok_or_else(|| invalid("app envelope id or seq missing or not an unsigned integer"))
}

fn flag(value: Option<ValueRef<'_>>) -> io::Result<Option<bool>> {
    match value {
        None => Ok(None),
        Some(ValueRef::Boolean(last)) => Ok(Some(last)),
        Some(_) => Err(invalid("app envelope last not a boolean")),
    }
}

fn binary(value: Option<ValueRef<'_>>) -> io::Result<Vec<u8>> {
    match value {
        Some(ValueRef::Binary(bytes)) => Ok(bytes.to_vec()),
        _ => Err(invalid("app envelope payload missing or not binary")),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::{Complete, Limits};
    use super::*;
    use host_door_client::ws::Frame as ClientFrame;
    use proptest::prelude::*;
    use proptest::sample::Index;
    use rmpv::Value;
    use std::io::Write;
    use std::num::NonZeroUsize;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;
    use tungstenite::protocol::frame::Frame as RawFrame;
    use tungstenite::protocol::frame::coding::{Data, OpCode};
    use tungstenite::protocol::{Role, WebSocketConfig};
    use tungstenite::{Message, WebSocket};
    use zstd::stream::write::Encoder;

    type Peer = WebSocket<UnixStream>;

    /// The catalogue's default for [`Limits::decoded`].
    const DEFAULT: usize = 4 << 20;

    /// The reason an envelope over the limit is refused with, whatever else is wrong with it.
    const OVER: &str = "app envelope over the decoded limit";

    /// This end of a connection on `stream`, whose peer advertised `codecs`.
    fn wire<S: Read + Write>(stream: S, decoded: usize, codecs: &[&str]) -> Wire<S> {
        let limits = Limits {
            decoded: Some(decoded),
            threshold: 1024,
            chunk: NonZeroUsize::new(1024).unwrap(),
        };
        let codecs = codecs.iter().map(|codec| codec.to_string()).collect();
        let socket = WebSocket::from_raw_socket(stream, Role::Server, None);
        Wire::new(socket, limits, codecs)
    }

    /// Such a peer and this end, over one real local socket pair.
    fn connected(limit: usize, codecs: &[&str]) -> (Peer, Wire<UnixStream>) {
        let (client, server) = UnixStream::pair().unwrap();
        for end in [&client, &server] {
            end.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            end.set_write_timeout(Some(Duration::from_secs(10)))
                .unwrap();
        }
        let client = WebSocket::from_raw_socket(client, Role::Client, None);
        (client, wire(server, limit, codecs))
    }

    /// The calls that one message from such a peer brings to the route, how the pump ended and the
    /// peer's end. The peer closes behind its message, so that a pump that goes on ends as well.
    fn pumped(
        limit: usize,
        codecs: &[&str],
        message: impl Into<Message>,
    ) -> (Vec<Frame>, io::Result<()>, Peer) {
        let (mut client, mut wire) = connected(limit, codecs);
        // A local socket may buffer less than one message, even after compression.
        let mut calls = Vec::new();
        let end = std::thread::scope(|scope| {
            let pump = scope.spawn(|| {
                wire.pump(|call| {
                    calls.push(call.clone());
                    Ok(b"answer".to_vec())
                })
            });
            client.send(message.into()).unwrap();
            client.close(None).unwrap();
            pump.join().unwrap()
        });
        (calls, end, client)
    }

    /// The code this end closed the connection with. The peers here close with none, and none is
    /// what the reply to that gives back.
    fn closed_with(client: &mut Peer) -> Option<u16> {
        loop {
            if let Message::Close(close) = client.read().unwrap() {
                return close.map(|close| close.code.into());
            }
        }
    }

    /// Asserts that one message is one call with this payload.
    fn read(limit: usize, codecs: &[&str], message: Vec<u8>, payload: &[u8]) {
        let (calls, end, _) = pumped(limit, codecs, message);
        end.unwrap();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].payload == payload, "another payload");
    }

    /// Asserts that one message is refused, that nothing of it reaches the route and that it closes
    /// the connection with a protocol error. Gives the reason.
    fn refused(limit: usize, codecs: &[&str], message: impl Into<Message>, why: &str) -> String {
        let (calls, end, mut client) = pumped(limit, codecs, message);
        assert!(calls.is_empty(), "{why}: reached the route");
        let end = end.expect_err(why);
        assert_eq!(end.kind(), io::ErrorKind::InvalidData, "{why}");
        assert_eq!(closed_with(&mut client), Some(1002), "{why}");
        end.to_string()
    }

    /// A call as the door client writes it, in an envelope of exactly `size` bytes (over 64 KiB).
    fn call(size: usize) -> (ClientFrame, Vec<u8>) {
        let call = |len: usize| ClientFrame {
            kind: "rpc.request".into(),
            id: 7,
            seq: 0,
            last: None,
            payload: (0..len).map(|at| (at / 251) as u8).collect(),
        };
        let around = call(1 << 16).encode().unwrap().len() - (1 << 16);
        let call = call(size - around);
        let envelope = call.encode().unwrap();
        assert_eq!(envelope.len(), size);
        (call, envelope)
    }

    /// A call that takes less than a socket's buffer, however it is sent.
    fn small() -> ClientFrame {
        ClientFrame {
            kind: "rpc.request".into(),
            id: 7,
            seq: 0,
            last: None,
            payload: vec![7; 64],
        }
    }

    fn map(fields: Vec<(&str, Value)>) -> Vec<u8> {
        let fields = fields.into_iter().map(|(name, value)| (name.into(), value));
        let mut bytes = Vec::new();
        rmpv::encode::write_value(&mut bytes, &Value::Map(fields.collect())).unwrap();
        bytes
    }

    fn wrapper(frame: &[u8]) -> Vec<u8> {
        map(vec![
            ("codec", "zstd".into()),
            ("payload", Value::Binary(frame.to_vec())),
        ])
    }

    /// One zstd frame that names the length of `bytes`.
    fn named(bytes: &[u8]) -> Vec<u8> {
        zstd::bulk::compress(bytes, 3).unwrap()
    }

    /// One zstd frame that does not, with a checksum and a window of `log` as a power of two.
    fn unnamed(bytes: &[u8], log: u32) -> Vec<u8> {
        let mut encoder = Encoder::new(Vec::new(), 1).unwrap();
        encoder.include_checksum(true).unwrap();
        encoder.window_log(log).unwrap();
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn ws_server_bound_negotiated_zstd_decode_public() {
        let (sent, envelope) = call(DEFAULT);
        let message = wrapper(&named(&envelope));
        assert!(message.len() < DEFAULT / 64, "{}", message.len());

        let (calls, end, mut client) = pumped(DEFAULT, &["zstd"], message);
        end.unwrap();
        assert_eq!(calls.len(), 1);
        let read = &calls[0];
        assert_eq!((&read.kind, read.id, read.seq), (&sent.kind, 7, 0));
        assert_eq!(read.last, None);
        assert!(read.payload == sent.payload, "another payload");
        // The answer is under the threshold of what is sent in a codec, so it comes plain.
        let answer = ClientFrame::decode(&client.read().unwrap().into_data()).unwrap();
        assert_eq!((answer.id, &answer.payload[..]), (7, &b"answer"[..]));

        // One byte more closes the connection with a protocol error, and no call is routed.
        let (_, over) = call(DEFAULT + 1);
        let over = wrapper(&named(&over));
        assert_eq!(refused(DEFAULT, &["zstd"], over, "one byte over"), OVER);
    }

    #[test]
    fn the_default_and_an_owners_limit_hold_to_the_byte_of_the_decoded_envelope() {
        for limit in [DEFAULT, 1 << 20, 6 << 20] {
            let (call, at) = call(limit);
            let (_, over) = self::call(limit + 1);
            for frame in [named, |bytes: &[u8]| unnamed(bytes, 23)] {
                read(limit, &["zstd"], wrapper(&frame(&at)), &call.payload);
                let over = wrapper(&frame(&over));
                assert_eq!(refused(limit, &["zstd"], over, "one byte over"), OVER);
            }
        }
    }

    #[test]
    fn a_wrapper_the_peer_did_not_agree_on_is_refused() {
        let (call, envelope) = call(1 << 17);
        let message = wrapper(&named(&envelope));
        read(DEFAULT, &["future", "zstd"], message.clone(), &call.payload);
        for codecs in [&[][..], &["future"], &["ZSTD"], &["zstd2", ""]] {
            refused(DEFAULT, codecs, message.clone(), "not agreed on");
        }
    }

    #[test]
    fn a_nested_or_malformed_wrapper_is_refused() {
        let (call, envelope) = call(1 << 17);
        let limit = envelope.len();
        let frame = unnamed(&envelope, 20);
        read(limit, &["zstd"], wrapper(&frame), &call.payload);

        let mut damaged = frame.clone();
        *damaged.last_mut().unwrap() ^= 1;
        let half = envelope.len() / 2;
        let halves = [named(&envelope[..half]), named(&envelope[half..])];
        let skipped = b"\x50\x2a\x4d\x18\x01\x00\x00\x00\xff";
        let frames = [
            ("nested", named(&wrapper(&frame))),
            ("no frame", Vec::new()),
            ("no zstd", envelope[..64].to_vec()),
            ("cut", frame[..frame.len() - 1].to_vec()),
            ("damaged", damaged),
            ("a byte after", [&frame[..], b"\0"].concat()),
            ("two frames", halves.concat()),
            ("skipped before", [&skipped[..], &frame].concat()),
            ("skipped after", [&frame[..], skipped].concat()),
            ("empty", named(b"")),
            ("no envelope", named(b"\x90")),
            ("two envelopes", named(&envelope[..64].repeat(2))),
        ];
        for (why, frame) in frames {
            refused(limit, &["zstd"], wrapper(&frame), why);
        }

        let payload = || ("payload", Value::Binary(frame.clone()));
        let codec = || ("codec", Value::from("zstd"));
        let wrappers = [
            ("another codec", vec![("codec", "gzip".into()), payload()]),
            ("codec no text", vec![("codec", Value::Nil), payload()]),
            ("no payload", vec![codec()]),
            ("text payload", vec![codec(), ("payload", "zstd".into())]),
            ("codec twice", vec![codec(), codec(), payload()]),
            ("payload twice", vec![codec(), payload(), payload()]),
            ("beside", vec![codec(), payload(), ("id", 7.into())]),
        ];
        for (why, wrapper) in wrappers {
            refused(limit, &["zstd"], map(wrapper), why);
        }
    }

    #[test]
    fn no_claim_of_a_frame_gets_it_more_room_than_the_limit() {
        // 256 MiB of zeros in a few KiB, then a frame of one byte that claims 2^40 of them, then
        // small envelopes in a larger window than is granted, and in the largest that is.
        let mut bomb = Vec::new();
        let zeros = io::repeat(0).take(256 << 20);
        zstd::stream::copy_encode(zeros, &mut bomb, 1).unwrap();
        assert_eq!(refused(DEFAULT, &["zstd"], wrapper(&bomb), "a bomb"), OVER);
        // Its end is never decoded: with that cut off it is still the limit that refuses it.
        bomb.pop();
        assert_eq!(refused(DEFAULT, &["zstd"], wrapper(&bomb), "cut"), OVER);
        let claim = b"\x28\xb5\x2f\xfd\xe0\0\0\0\0\0\x01\0\0\x09\0\0\0";
        refused(DEFAULT, &["zstd"], wrapper(claim), "a claimed length");
        let (call, envelope) = call(1 << 17);
        assert_eq!(window_log(usize::MAX), 27);
        for (limit, most) in [(1 << 17, 23), (DEFAULT, 23), (16 << 20, 24)] {
            assert_eq!(window_log(limit), most);
            let larger = wrapper(&unnamed(&envelope, most + 1));
            refused(limit, &["zstd"], larger, "a larger window");
            let largest = wrapper(&unnamed(&envelope, most));
            read(limit, &["zstd"], largest, &call.payload);
        }
    }

    #[test]
    fn what_else_a_peer_may_not_send_closes_the_connection_too() {
        let plain = small().encode().unwrap();
        let limit = plain.len();
        read(limit, &[], plain.clone(), &small().payload);
        assert_eq!(
            refused(limit - 1, &[], plain.clone(), "one byte over"),
            OVER
        );
        refused(limit, &[], vec![0xc1], "no MessagePack");
        refused(limit, &[], Message::text("{}"), "text");
        // No extension is agreed on, permessage-deflate as little as another.
        let mut deflated = RawFrame::message(plain, OpCode::Data(Data::Binary), true);
        deflated.header_mut().rsv1 = true;
        refused(limit, &["zstd"], Message::Frame(deflated), "deflated");

        // Upstream may give the socket a bound of its own, which then meets the message first.
        let (mut client, mut wire) = connected(DEFAULT, &[]);
        let bound = |config: &mut WebSocketConfig| config.max_message_size = Some(limit);
        wire.tx.socket.set_config(bound);
        client.send(vec![0; limit + 1].into()).unwrap();
        let refused = wire.receive().unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
        assert_eq!(closed_with(&mut client), Some(1002));
    }

    #[test]
    fn nothing_behind_a_refused_message_is_read() {
        let (mut client, mut wire) = connected(DEFAULT, &["zstd"]);
        // Both are on their way before the peer can learn that the first closed the connection.
        client.send(vec![0xc1].into()).unwrap();
        client.send(small().encode().unwrap().into()).unwrap();
        for kind in [io::ErrorKind::InvalidData, io::ErrorKind::UnexpectedEof] {
            let end = wire.pump(|_| panic!("reached the route"));
            assert_eq!(end.unwrap_err().kind(), kind);
        }
        let closed = wire.receive().unwrap_err();
        assert_eq!(closed.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_refused_message_closes_the_pump_that_reads_without_waiting_too() {
        let (mut client, mut wire) = connected(DEFAULT, &["zstd"]);
        let envelope = small().encode().unwrap();
        let nested = wrapper(&named(&wrapper(&named(&envelope))));
        for message in [wrapper(&named(&envelope)), nested, envelope] {
            client.send(message.into()).unwrap();
        }
        let mut queued = Vec::new();
        let end = wire.pump_queued(|call, complete: Complete| {
            queued.push((call, complete));
            Ok(())
        });
        assert_eq!(end.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(closed_with(&mut client), Some(1002));
        // The call before the refused message, and nothing of it or behind it.
        let calls: Vec<_> = queued.into_iter().map(|(call, _)| call).collect();
        assert_eq!(calls, [small().payload]);
    }

    #[test]
    fn a_refusal_is_told_as_it_is_when_the_peer_is_gone() {
        let (mut client, mut wire) = connected(DEFAULT, &["zstd"]);
        client.send(vec![0xc1].into()).unwrap();
        drop(client);
        let refused = wire.receive().unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_read_that_times_out_closes_nothing() {
        let (mut client, mut wire) = connected(DEFAULT, &[]);
        let soon = Some(Duration::from_millis(1));
        wire.tx.socket.get_ref().set_read_timeout(soon).unwrap();
        let late = wire.receive().unwrap_err();
        assert_ne!(late.kind(), io::ErrorKind::InvalidData);
        client.send(small().encode().unwrap().into()).unwrap();
        assert_eq!(wire.receive().unwrap().payload, small().payload);
    }

    /// One byte over and over, which zstd makes small, or noise, which it can only make larger.
    fn payloads() -> impl Strategy<Value = Vec<u8>> {
        let same = (any::<u8>(), 256_usize..100_000).prop_map(|(byte, len)| vec![byte; len]);
        prop_oneof![same, proptest::collection::vec(any::<u8>(), 256..20_000)]
    }

    proptest! {
        // The law of the limit: a wrapped envelope is read exactly when neither it nor the message
        // around it is over the limit, and as it was written, whether or not its frame names a
        // length.
        #[test]
        fn a_wrapped_envelope_is_read_exactly_when_it_is_within_the_limit(
            id in any::<u64>(),
            last in any::<Option<bool>>(),
            payload in payloads(),
            names_its_length in any::<bool>(),
            by in -3_isize..4,
        ) {
            let sent = ClientFrame { kind: "event".into(), id, seq: 1, last, payload };
            let envelope = sent.encode().unwrap();
            let frame = if names_its_length { named(&envelope) } else { unnamed(&envelope, 21) };
            let message = wrapper(&frame);
            let limit = envelope.len().max(message.len()).saturating_add_signed(by);
            let read = wire(io::Cursor::new(Vec::new()), limit, &["zstd"]).decode(&message);
            if by < 0 {
                prop_assert_eq!(read.unwrap_err().kind(), io::ErrorKind::InvalidData);
            } else {
                let sent = Frame { kind: sent.kind, id, seq: 1, last, payload: sent.payload };
                prop_assert_eq!(read.unwrap(), sent);
            }
        }

        // The law of a refusal: whatever a message holds, it is read, or it closes the connection
        // with a protocol error and nothing of it reaches the route.
        #[test]
        fn a_damaged_message_is_read_or_closes_the_connection(
            wrapped in any::<bool>(),
            damage in proptest::collection::vec((any::<Index>(), any::<u8>()), 0..3),
            cut in proptest::option::of(any::<Index>()),
        ) {
            let envelope = small().encode().unwrap();
            let mut message = if wrapped { wrapper(&named(&envelope)) } else { envelope };
            for (at, byte) in damage {
                *at.get_mut(&mut message) = byte;
            }
            if let Some(cut) = cut {
                message.truncate(cut.index(message.len()));
            }
            let (calls, end, mut client) = pumped(DEFAULT, &["zstd"], message);
            let code = closed_with(&mut client);
            if let Err(error) = end {
                prop_assert_eq!(error.kind(), io::ErrorKind::InvalidData);
                prop_assert!(calls.is_empty());
                prop_assert_eq!(code, Some(1002));
            } else {
                prop_assert_eq!(code, None);
            }
        }
    }
}
