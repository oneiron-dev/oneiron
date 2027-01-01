mod peer;
use host_door_client::{
    OwnKey,
    ws::{Wire, codec},
};
use peer::*;
use rmpv::Value;
use std::{
    io::{ErrorKind, Write},
    thread,
};
use tungstenite::{
    Message,
    protocol::frame::{
        Frame as RawFrame,
        coding::{CloseCode, Data, OpCode},
    },
};
fn bin(bytes: &[u8]) -> Value {
    Value::Binary(bytes.to_vec())
}

fn map(fields: &[(&str, Value)]) -> Vec<u8> {
    let entry = |(name, value): &(&str, Value)| ((*name).into(), value.clone());
    pack(Value::Map(fields.iter().map(entry).collect()))
}

fn answer(id: u64, seq: u64, last: bool, payload: &[u8]) -> Vec<u8> {
    envelope("rpc.response", id, seq, Some(last), payload)
}

/// One zstd frame, which leaves out the size of what it holds.
fn compress(plain: &[u8]) -> Vec<u8> {
    zstd::encode_all(plain, 3).unwrap()
}

fn named(codec: &str, compressed: &[u8]) -> Vec<u8> {
    map(&[("codec", codec.into()), ("payload", bin(compressed))])
}

fn wrap(envelope: &[u8]) -> Vec<u8> {
    named("zstd", &compress(envelope))
}

/// What is wrong with a message, and the message. The good one is `wrap(&rest)`.
fn bad_messages() -> Vec<(&'static str, Message)> {
    let rest = answer(7, 1, true, b"rest");
    let whole = compress(&rest);
    let codec = || ("codec", Value::from("zstd"));
    let payload = || ("payload", bin(&whole));
    let and_more = |bytes: &[u8]| [bytes, &[0xc0]].concat();
    let mut deflated = RawFrame::message(rest.clone(), OpCode::Data(Data::Binary), true);
    deflated.header_mut().rsv1 = true;
    let bad = [
        ("codec not offered", named("gzip", &whole)),
        ("deflate as the codec", named("permessage-deflate", &whole)),
        ("wrapper in a wrapper", wrap(&wrap(&rest))),
        (
            "field beside the two",
            map(&[("id", 7.into()), codec(), payload()]),
        ),
        (
            "payload named codec",
            map(&[codec(), ("codec", bin(&whole))]),
        ),
        (
            "payload named otherwise",
            map(&[codec(), ("data", bin(&whole))]),
        ),
        ("codec twice", map(&[codec(), codec(), payload()])),
        ("payload twice", map(&[codec(), payload(), payload()])),
        ("no payload", map(&[codec()])),
        ("no codec", map(&[payload()])),
        ("codec not text", map(&[("codec", bin(b"zstd")), payload()])),
        (
            "payload not binary",
            map(&[codec(), ("payload", "text".into())]),
        ),
        ("no map", pack(Value::Array(vec![codec().1, payload().1]))),
        ("bytes after the wrapper", and_more(&wrap(&rest))),
        (
            "bytes after the zstd frame",
            named("zstd", &and_more(&whole)),
        ),
        ("bytes after the envelope", wrap(&and_more(&rest))),
        (
            "zstd frame cut short",
            named("zstd", &whole[..whole.len() - 1]),
        ),
        (
            "envelope over the limit",
            wrap(&answer(7, 1, true, &vec![0; LIMIT])),
        ),
    ];
    let mut bad: Vec<_> = bad.map(|(why, bytes)| (why, Message::binary(bytes))).into();
    bad.push(("message marked as deflated", Message::Frame(deflated)));
    bad
}

#[test]
fn a_bad_message_closes_with_1002_and_delivers_nothing() {
    let own = OwnKey::in_memory();
    let key = own.public();
    for (why, message) in bad_messages() {
        for raw in [false, true] {
            let (client, server) = pair();
            let message = message.clone();
            let host = thread::spawn(move || {
                let mut ws = peer(server, key, &["zstd"]);
                expect(&mut ws, "rpc.request", 7, b"act");
                // The first part is good. It must not be delivered without the rest.
                let part = wrap(&answer(7, 0, false, b"part"));
                ws.send(Message::binary(part)).unwrap();
                ws.send(message).unwrap();
                expect_close(&mut ws, CloseCode::Protocol);
            });
            let mut wire = Wire::open(client, URI, &own, LIMIT).unwrap();
            let answered = if raw {
                wire.raw_call(&own, 7, "act", b"act").map(drop)
            } else {
                wire.call(&own, 7, b"act").map(drop)
            };
            let answered = answered.map_err(|error| error.kind());
            assert_eq!(answered, Err(ErrorKind::InvalidData), "{why}");
            assert!(wire.call(&own, 8, b"act").is_err(), "{why}");
            assert!(host.join().is_ok(), "{why}");
        }
    }
}

// A single checksummed frame crossing several 128 KiB blocks. The envelope
// must fit both before and after decoding, even when zstd omits its size.
#[test]
fn both_limits_hold_with_or_without_a_pledged_size() {
    let bytes: Vec<_> = (0..400_000u32).map(|i| (i / 7) as u8).collect();
    let plain = answer(7, 0, true, &bytes);
    for named_size in [true, false] {
        let mut encoder = zstd::Encoder::new(Vec::new(), 3).unwrap();
        encoder.include_checksum(true).unwrap();
        encoder.window_log(20).unwrap();
        encoder
            .set_pledged_src_size(named_size.then_some(plain.len() as u64))
            .unwrap();
        encoder.write_all(&plain).unwrap();
        let frame = encoder.finish().unwrap();
        let size = zstd::zstd_safe::get_frame_content_size(&frame).unwrap();
        assert_eq!(size, named_size.then_some(plain.len() as u64));
        let wrapped = named("zstd", &frame);
        let read = |limit| codec::decode(&wrapped, &["zstd".into()], limit);
        for limit in [plain.len(), plain.len() + 1, usize::MAX] {
            assert!(read(limit).unwrap().payload == bytes);
        }
        for limit in [0, 1, wrapped.len() - 1, wrapped.len(), plain.len() - 1] {
            let err = read(limit).unwrap_err();
            let why = if limit < wrapped.len() {
                "frame exceeds the decoded limit"
            } else {
                "zstd frame exceeds the decoded limit"
            };
            assert_eq!(err.kind(), ErrorKind::InvalidData);
            assert_eq!(err.to_string(), why);
        }
        let mut damaged = frame;
        *damaged.last_mut().unwrap() ^= 1;
        assert_invalid(&damaged, "invalid zstd frame");
    }
}

fn assert_invalid(frame: &[u8], reason: &str) {
    let wrapper = named("zstd", frame);
    let err = codec::decode(&wrapper, &["zstd".into()], LIMIT).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert_eq!(err.to_string(), reason);
}

#[test]
fn exactly_one_complete_frame_must_hold_an_envelope() {
    let frame = compress(&answer(7, 0, true, b"inner bytes"));
    for end in 0..frame.len() {
        assert_invalid(&frame[..end], "invalid zstd frame");
    }
    assert_invalid(b"no frame at all", "invalid zstd frame");
    let skippable = [0x50, 0x2a, 0x4d, 0x18, 1, 0, 0, 0, 0xff];
    for two in [
        [&frame[..], &[0]].concat(),
        [&frame[..], &frame].concat(),
        [&frame[..], &skippable].concat(),
        [&skippable[..], &frame].concat(),
    ] {
        assert_invalid(&two, "trailing data after the zstd frame");
    }
    for empty in [&skippable[..], &compress(b"")] {
        assert_invalid(empty, "invalid MessagePack");
    }
}
