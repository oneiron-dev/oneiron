//! The peer shares RFC 6455, MessagePack and zstd with the client. It writes every envelope, bare
//! or wrapped, by hand: in particular it never uses Frame to read or write the wire.

use core_base::hex;
use core_people::Challenge;
use core_secret::PublicKey;
use host_door_client::OwnKey;
use host_door_client::answers::RawAnswer;
use host_door_client::ws::{Frame, Wire, codec};
use rmpv::Value;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;
use tungstenite::handshake::server::{Request, Response};
use tungstenite::protocol::frame::Frame as RawFrame;
use tungstenite::protocol::frame::coding::{CloseCode, Data, OpCode};
use tungstenite::{Message, WebSocket, accept, accept_hdr};
use zstd::zstd_safe::get_frame_content_size;

const URI: &str = "ws://localhost/door";
const LIMIT: usize = 4 * 1024 * 1024;

type Peer = WebSocket<TcpStream>;

fn pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    for stream in [&client, &server] {
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
    }
    (client, server)
}

fn pack(value: Value) -> Vec<u8> {
    let mut data = Vec::new();
    rmpv::encode::write_value(&mut data, &value).unwrap();
    data
}

fn bin(bytes: &[u8]) -> Value {
    Value::Binary(bytes.to_vec())
}

fn map(fields: &[(&str, Value)]) -> Vec<u8> {
    let entry = |(name, value): &(&str, Value)| ((*name).into(), value.clone());
    pack(Value::Map(fields.iter().map(entry).collect()))
}

fn answer(id: u64, seq: u64, last: bool, payload: &[u8]) -> Vec<u8> {
    map(&[
        ("type", "rpc.response".into()),
        ("id", id.into()),
        ("seq", seq.into()),
        ("last", last.into()),
        ("payload", bin(payload)),
    ])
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

/// The client's next message is one bare envelope, whatever its peer can read.
fn expect(peer: &mut Peer, kind: &str, id: u64, payload: &[u8]) {
    let Message::Binary(bytes) = peer.read().unwrap() else {
        panic!("expected binary")
    };
    let mut input = &bytes[..];
    let envelope = rmpv::decode::read_value(&mut input).unwrap();
    assert!(input.is_empty());
    assert_eq!(envelope.as_map().unwrap().len(), 4);
    assert_eq!(envelope["type"].as_str(), Some(kind));
    assert_eq!(envelope["id"].as_u64(), Some(id));
    assert_eq!(envelope["seq"].as_u64(), Some(0));
    assert_eq!(envelope["payload"], bin(payload));
}

fn expect_close(peer: &mut Peer, code: CloseCode) {
    let Message::Close(Some(close)) = peer.read().unwrap() else {
        panic!("expected close")
    };
    assert_eq!(close.code, code);
    let _ = peer.flush();
}

fn challenge(stream: &mut TcpStream, key: PublicKey) {
    let challenge = Challenge {
        vault: None,
        machine: key.id(),
        nonce: host_door_client::fresh_bytes(),
        at: Default::default(),
    };
    writeln!(stream, "{}", serde_json::to_string(&challenge).unwrap()).unwrap();
}

/// Both hellos of one new connection. Each end offers to read zstd.
fn peer(mut stream: TcpStream, key: PublicKey) -> Peer {
    challenge(&mut stream, key);
    let mut peer = accept(stream).unwrap();
    let offer = pack(Value::Array(vec!["zstd".into()]));
    expect(&mut peer, "hello", 0, &offer);
    let hello = map(&[
        ("type", "hello".into()),
        ("id", 0.into()),
        ("seq", 0.into()),
        ("payload", bin(&offer)),
    ]);
    peer.send(Message::binary(hello)).unwrap();
    peer
}

#[test]
fn each_connection_offers_zstd_and_both_consumers_get_the_original_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let own = OwnKey::make(dir.path()).unwrap();
    let key = own.public();
    let output: Vec<u8> = (0..60_000u32).map(|i| ((i * i) >> 7) as u8).collect();
    let reply = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "result": {"answer": "done", "receipt": {"id": 4}, "output_raw": hex::encode(&output)},
    });
    let line = format!("{reply}\n").into_bytes();
    for _ in 0..2 {
        let (client, server) = pair();
        thread::scope(|scope| {
            let host = scope.spawn(|| {
                let mut ws = peer(server, key);
                for id in 1..=4 {
                    expect(&mut ws, "rpc.request", id, b"act");
                    let plain = answer(id, 0, true, &line);
                    let wrapped = wrap(&plain);
                    assert!(wrapped.len() < plain.len());
                    let bytes = if id % 2 == 1 { wrapped } else { plain };
                    ws.send(Message::binary(bytes)).unwrap();
                }
                expect(&mut ws, "rpc.request", 5, b"act");
                let (part, rest) = output.split_at(9);
                for envelope in [answer(5, 0, false, part), answer(5, 1, true, rest)] {
                    ws.send(Message::binary(wrap(&envelope))).unwrap();
                }
                expect_close(&mut ws, CloseCode::Normal);
            });
            let mut wire = Wire::open(client, URI, &own, LIMIT).unwrap();
            let raw = |wire: &mut Wire, id| match wire.raw_call(&own, id, "act", b"act") {
                Ok(RawAnswer::Reached { line, output }) => (line, output.unwrap()),
                _ => panic!("lost answer {id}"),
            };
            // Answers 1 and 3 came wrapped, 2 and 4 plain: neither consumer can tell.
            assert!(wire.call(&own, 1, b"act").unwrap() == line);
            assert!(raw(&mut wire, 2) == (line.clone(), output.clone()));
            assert!(raw(&mut wire, 3) == (line.clone(), output.clone()));
            assert!(wire.call(&own, 4, b"act").unwrap() == line);
            assert!(wire.call(&own, 5, b"act").unwrap() == output);
            wire.close().unwrap();
            host.join().unwrap();
        });
    }
}

#[test]
fn only_a_known_codec_that_was_negotiated_is_opened_and_only_within_the_limit() {
    let frame = Frame {
        kind: "event".into(),
        id: 7,
        seq: 9,
        last: None,
        payload: vec![0; 5000],
    };
    let plain = frame.encode().unwrap();
    let names = |list: &[&str]| -> Vec<String> { list.iter().map(|&name| name.into()).collect() };
    let zstd = names(&["other", "zstd"]);
    let sized = zstd::bulk::compress(&plain, 3).unwrap();
    for (names_its_size, compressed) in [(true, sized), (false, compress(&plain))] {
        let size = get_frame_content_size(&compressed).unwrap();
        assert_eq!(size.is_some(), names_its_size);
        let wrapped = named("zstd", &compressed);
        let opened = codec::decode(&wrapped, &zstd, plain.len()).unwrap();
        assert_eq!(opened, frame);
        for (negotiated, limit) in [
            (&zstd, plain.len() - 1),
            (&names(&[]), LIMIT),
            (&names(&["zst", "ZSTD", "gzip"]), LIMIT),
        ] {
            let error = codec::decode(&wrapped, negotiated, limit).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidData);
        }
    }
    // MessagePack gives the fields of a map no order.
    let payload = ("payload", bin(&compress(&plain)));
    let turned = map(&[payload, ("codec", "zstd".into())]);
    assert_eq!(codec::decode(&turned, &zstd, LIMIT).unwrap(), frame);
    // To call a codec negotiated is not to have a decoder for it.
    let unknown = named("gzip", &compress(&plain));
    assert!(codec::decode(&unknown, &names(&["gzip"]), LIMIT).is_err());
    assert_eq!(codec::decode(&plain, &[], LIMIT).unwrap(), frame);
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
    let dir = tempfile::tempdir().unwrap();
    let own = OwnKey::make(dir.path()).unwrap();
    let key = own.public();
    for (why, message) in bad_messages() {
        for raw in [false, true] {
            let (client, server) = pair();
            let message = message.clone();
            let host = thread::spawn(move || {
                let mut ws = peer(server, key);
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

#[test]
fn a_server_that_answers_with_permessage_deflate_gets_no_hello() {
    let dir = tempfile::tempdir().unwrap();
    let own = OwnKey::make(dir.path()).unwrap();
    let key = own.public();
    let (client, mut server) = pair();
    let host = thread::spawn(move || {
        challenge(&mut server, key);
        let deflate = |_: &Request, mut response: Response| {
            let value = "permessage-deflate".parse().unwrap();
            let headers = response.headers_mut();
            headers.insert("Sec-WebSocket-Extensions", value);
            Ok(response)
        };
        let mut ws = accept_hdr(server, deflate).unwrap();
        assert_eq!(ws.get_mut().read(&mut [0; 1]).unwrap(), 0);
    });
    let opened = Wire::open(client, URI, &own, LIMIT).map(drop);
    assert_eq!(opened.unwrap_err().kind(), ErrorKind::InvalidData);
    host.join().unwrap();
}
