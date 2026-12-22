//! The peer shares only RFC 6455, MessagePack and the engine's public proof types
//! with the client. In particular it never uses Frame to read or write the wire.

use core_base::{hex, register::Name};
use core_people::{Challenge, proof::PURPOSE_CALLER_PROOF};
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_vault::{ActBody, SignedAct};
use host_door_client::answers::{RawAnswer, raw_call};
use host_door_client::ws::{Frame, Wire, codec, rpc::Inbox};
use host_door_client::{Caller, DOOR_VAR, OwnKey};
use rmpv::Value;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::thread;
use std::time::Duration;
use tungstenite::handshake::server::Request;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Message, WebSocket, accept_hdr};

const URI: &str = "ws://localhost/door";
const LIMIT: usize = 4 * 1024 * 1024;
const DONE: &[u8] = concat!(
    r#" {"jsonrpc":"2.0","id":1,"result":{"answer":"done","receipt":{"id":4},"#,
    r#""output_raw":"00FF800a"}}"#,
    "\n"
)
.as_bytes();
const HELD: &[u8] = concat!(
    r#"{"jsonrpc":"2.0","id":1,"result":{"answer":"held","receipt":{},"held":"later"}}"#,
    "\n"
)
.as_bytes();
const REFUSED: &[u8] = concat!(
    r#"{"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"no","#,
    r#""data":{"word":"gate.no","why":"closed","receipt":{"id":6}}}}"#,
    "\n"
)
.as_bytes();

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

fn challenge(stream: &mut TcpStream, key: PublicKey) -> Challenge {
    let challenge = Challenge {
        vault: None,
        machine: key.id(),
        nonce: host_door_client::fresh_bytes(),
        at: Default::default(),
    };
    writeln!(stream, "{}", serde_json::to_string(&challenge).unwrap()).unwrap();
    challenge
}

fn verify(request: &Request, key: PublicKey, challenge: &Challenge) {
    assert_eq!(request.method(), "GET");
    assert_eq!(request.uri().path(), "/door");
    assert!(request.uri().query().is_none());
    let headers = request.headers();
    assert_eq!(headers.get_all("X-Oneiron-Proof").iter().count(), 1);
    for name in ["Authorization", "Cookie", "Sec-WebSocket-Extensions"] {
        assert!(!headers.contains_key(name));
    }
    let proof = request.headers()["X-Oneiron-Proof"].to_str().unwrap();
    let caller: Caller = serde_json::from_slice(&hex::decode_vec(proof).unwrap()).unwrap();
    assert_eq!(key, caller.key);
    assert!(caller.second.is_none());
    assert!(core_secret::verify(
        &key,
        PURPOSE_CALLER_PROOF,
        &challenge.message(),
        &caller.signature
    ));
}

fn pack(value: Value) -> Vec<u8> {
    let mut data = Vec::new();
    rmpv::encode::write_value(&mut data, &value).unwrap();
    data
}

fn fields(kind: &str, id: u64, payload: &[u8]) -> Vec<(Value, Value)> {
    vec![
        ("payload".into(), Value::Binary(payload.to_vec())),
        ("type".into(), kind.into()),
        ("seq".into(), 0.into()),
        ("id".into(), id.into()),
    ]
}

fn send(peer: &mut Peer, kind: &str, id: u64, payload: &[u8]) {
    let mut envelope = fields(kind, id, payload);
    if kind == "rpc.response" {
        envelope.push(("last".into(), true.into()));
    }
    let bytes = pack(Value::Map(envelope));
    peer.send(Message::binary(bytes)).unwrap();
}

fn expect(peer: &mut Peer, kind: &str, id: u64, payload: &[u8]) {
    let Message::Binary(bytes) = peer.read().unwrap() else {
        panic!("expected binary")
    };
    let mut input = &bytes[..];
    let frame = rmpv::decode::read_value(&mut input).unwrap();
    assert!(input.is_empty());
    assert_eq!(frame.as_map().unwrap().len(), 4, "last must be omitted");
    assert_eq!(frame["type"].as_str(), Some(kind));
    assert_eq!(frame["id"].as_u64(), Some(id));
    assert_eq!(frame["seq"].as_u64(), Some(0));
    assert_eq!(frame["payload"], Value::Binary(payload.to_vec()));
}

fn upgrade(mut stream: TcpStream, key: PublicKey) -> Peer {
    let fresh = challenge(&mut stream, key);
    let mut peer = accept_hdr(stream, |request: &Request, response| {
        verify(request, key, &fresh);
        Ok(response)
    })
    .unwrap();
    expect(
        &mut peer,
        "hello",
        0,
        &pack(Value::Array(vec!["zstd".into()])),
    );
    peer
}

fn peer(stream: TcpStream, key: PublicKey, decoders: &[&str]) -> Peer {
    let mut peer = upgrade(stream, key);
    let list = Value::Array(decoders.iter().map(|&name| name.into()).collect());
    send(&mut peer, "hello", 0, &pack(list));
    peer
}

fn expect_close(peer: &mut Peer, code: CloseCode) {
    let Message::Close(Some(close)) = peer.read().unwrap() else {
        panic!("expected close")
    };
    assert_eq!(close.code, code);
    let _ = peer.flush();
}

fn signed_act(folder: &Path, signer: PublicKey) -> Vec<u8> {
    let body = ActBody {
        vault: None,
        kind: Name::new("test.binary"),
        payload: vec![0xff, 0, b'\n', 0x80],
        signer,
        seq: 1,
        parents: vec![],
        at: Default::default(),
        actor: None,
    };
    let keys = Keystore::read(folder).unwrap();
    let act = SignedAct::sign(body, &keys, &KeyHandle(signer.id())).unwrap();
    postcard::to_allocvec(&act).unwrap()
}

fn compare_unix(line: &[u8], answer: RawAnswer) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("door");
    let listener = UnixListener::bind(&path).unwrap();
    let unix = thread::scope(|scope| {
        let caller = scope.spawn(|| raw_call(&path, r#"{"call":"same"}"#).unwrap());
        let (mut stream, _) = listener.accept().unwrap();
        BufReader::new(&stream).skip_until(b'\n').unwrap();
        stream.write_all(line).unwrap();
        caller.join().unwrap()
    });
    let reached = |reply| match reply {
        RawAnswer::Reached { line, output } => (line, output),
        other => panic!("lost answer: {other:?}"),
    };
    assert_eq!(reached(answer), reached(unix));
}

#[test]
fn one_upgrade_two_exchanges_for_only_the_proved_actor() {
    let dir = tempfile::tempdir().unwrap();
    let alice = OwnKey::make(dir.path()).unwrap();
    let bob = OwnKey::make(&dir.path().join("bob")).unwrap();
    let key = alice.public();
    let act = signed_act(dir.path(), key);
    let (client, server) = pair();
    thread::scope(|scope| {
        // One accepted stream and one HTTP upgrade. Both requests must follow its hello.
        let host = scope.spawn(|| {
            let mut ws = peer(server, key, &["future"]);
            expect(&mut ws, "rpc.request", 41, &act);
            send(&mut ws, "event", 41, b"not the answer");
            send(&mut ws, "rpc.response", 41, &[0, 0xff, 0x81]);
            expect(&mut ws, "rpc.request", 42, b"second");
            send(&mut ws, "rpc.response", 42, DONE);
            expect_close(&mut ws, CloseCode::Normal);
        });
        let mut wire = Wire::open(client, URI, &alice, LIMIT).unwrap();
        assert_eq!(wire.peer_decoders(), ["future"]);
        assert_eq!(wire.call(&alice, 41, &act).unwrap(), [0, 0xff, 0x81]);
        assert!(wire.call(&bob, 42, b"not Alice").is_err());
        assert!(wire.raw_call(&bob, 42, "bob", b"not Alice").is_err());
        let done = wire.raw_call(&alice, 42, "same", b"second").unwrap();
        wire.close().unwrap();
        host.join().unwrap();
        compare_unix(DONE, done);
    });
}

#[test]
fn held_and_refused_are_the_unix_answers() {
    let dir = tempfile::tempdir().unwrap();
    let own = OwnKey::make(dir.path()).unwrap();
    let key = own.public();
    let (client, server) = pair();
    let host = thread::spawn(move || {
        let mut ws = peer(server, key, &[]);
        expect(&mut ws, "rpc.request", 3, b"refused");
        send(&mut ws, "rpc.response", 3, REFUSED);
        for (id, reply) in [(1, HELD), (2, REFUSED)] {
            expect(&mut ws, "rpc.request", id, b"act");
            send(&mut ws, "rpc.response", id, reply);
        }
        expect_close(&mut ws, CloseCode::Normal);
    });
    let mut wire = Wire::open(client, URI, &own, LIMIT).unwrap();
    assert!(wire.call(&own, 3, b"refused").is_err());
    for (id, line) in [(1, HELD), (2, REFUSED)] {
        compare_unix(line, wire.raw_call(&own, id, "same", b"act").unwrap());
    }
    wire.close().unwrap();
    host.join().unwrap();
}

#[test]
fn lost_answer_keeps_its_name_and_reopen_proves_a_new_challenge() {
    let dir = tempfile::tempdir().unwrap();
    let own = OwnKey::make(dir.path()).unwrap();
    let key = own.public();
    for clean in [false, true] {
        let (client, server) = pair();
        let names: &[&str] = if clean { &[] } else { &["previous"] };
        let host = thread::spawn(move || {
            let mut ws = peer(server, key, names);
            expect(&mut ws, "rpc.request", 5, b"sent");
            if clean {
                ws.close(None).unwrap();
                assert_eq!(ws.read().unwrap(), Message::Close(None));
                assert!(matches!(
                    ws.read(),
                    Err(tungstenite::Error::ConnectionClosed)
                ));
            }
        });
        let mut wire = Wire::open(client, URI, &own, LIMIT).unwrap();
        assert_eq!(wire.peer_decoders(), names);
        let answer = wire
            .raw_call(&own, 5, "may have committed", b"sent")
            .unwrap();
        assert!(matches!(answer, RawAnswer::NotReached { call } if call == "may have committed"));
        host.join().unwrap();
    }
}

#[test]
fn failed_upgrade_sends_no_application_bytes_and_never_tries_unix() {
    // Give just this test a working Unix door, without mutating the environment
    // of any other test running in this process.
    let dir = tempfile::tempdir().unwrap();
    if std::env::var_os("WS_HOLD_CHILD").is_none() {
        let path = dir.path().join("trap");
        let trap = UnixListener::bind(&path).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "failed_upgrade_sends_no_application_bytes_and_never_tries_unix",
            ])
            .env(DOOR_VAR, &path)
            .env("WS_HOLD_CHILD", "1")
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}",
            String::from_utf8_lossy(&child.stdout)
        );
        trap.set_nonblocking(true).unwrap();
        assert_eq!(trap.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
        return;
    }
    let own = OwnKey::make(dir.path()).unwrap();
    let key = own.public();
    let (client, mut server) = pair();
    let host = thread::spawn(move || {
        let fresh = challenge(&mut server, key);
        let refused = accept_hdr(&mut server, |request: &Request, _| {
            verify(request, key, &fresh);
            Err(tungstenite::http::Response::builder()
                .status(403)
                .body(None)
                .unwrap())
        });
        assert!(matches!(
            refused,
            Err(tungstenite::HandshakeError::Failure(
                tungstenite::Error::Http(_)
            ))
        ));
        assert_eq!(server.read(&mut [0; 1]).unwrap(), 0);
    });
    assert!(Wire::open(client, URI, &own, LIMIT).is_err());
    host.join().unwrap();
}

#[test]
fn bad_binary_closes_with_1002_instead_of_delivering() {
    let dir = tempfile::tempdir().unwrap();
    let own = OwnKey::make(dir.path()).unwrap();
    let key = own.public();
    let frame = fields("rpc.response", 7, b"not delivered");
    let mut completed = frame.clone();
    completed.push(("last".into(), true.into()));
    let mut wrapped = frame.clone();
    wrapped.push(("codec".into(), "zstd".into()));
    let missing_last = pack(Value::Map(frame));
    let mut trailing = pack(Value::Map(completed));
    trailing.push(0xc0);
    let too_big = pack(Value::Map(fields("rpc.response", 7, &[0; 128])));
    for bytes in [
        pack(Value::Map(wrapped)),
        trailing,
        too_big,
        missing_last,
        vec![0xc1],
    ] {
        let (client, server) = pair();
        let host = thread::spawn(move || {
            let mut ws = peer(server, key, &["zstd"]);
            expect(&mut ws, "rpc.request", 7, b"asked");
            ws.send(Message::binary(bytes)).unwrap();
            expect_close(&mut ws, CloseCode::Protocol);
        });
        let mut wire = Wire::open(client, URI, &own, 128).unwrap();
        assert_eq!(
            wire.call(&own, 7, b"asked").unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        assert!(wire.call(&own, 8, b"again").is_err());
        host.join().unwrap();
    }
}

#[test]
fn hello_is_exactly_one_decoder_list() {
    let dir = tempfile::tempdir().unwrap();
    let own = OwnKey::make(dir.path()).unwrap();
    let key = own.public();
    let (client, server) = pair();
    let host = thread::spawn(move || {
        let mut ws = upgrade(server, key);
        send(&mut ws, "hello", 0, &[0x90, 0x90]);
        expect_close(&mut ws, CloseCode::Protocol);
    });
    assert!(Wire::open(client, URI, &own, LIMIT).is_err());
    host.join().unwrap();
}

#[test]
fn ambiguous_challenge_gets_no_proof_or_upgrade() {
    let dir = tempfile::tempdir().unwrap();
    let own = OwnKey::make(dir.path()).unwrap();
    let (client, mut server) = pair();
    let fresh = Challenge {
        vault: None,
        machine: own.public().id(),
        nonce: host_door_client::fresh_bytes(),
        at: Default::default(),
    };
    let json = serde_json::to_string(&fresh).unwrap();
    writeln!(server, "{{\"at\":1,{}", &json[1..]).unwrap();
    server.shutdown(std::net::Shutdown::Write).unwrap();
    assert!(Wire::open(client, URI, &own, LIMIT).is_err());
    assert_eq!(server.read(&mut [0; 1]).unwrap(), 0);
}

#[test]
fn short_parts_cannot_bypass_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    let own = OwnKey::make(dir.path()).unwrap();
    let key = own.public();
    let (client, server) = pair();
    let host = thread::spawn(move || {
        let mut ws = peer(server, key, &[]);
        expect(&mut ws, "rpc.request", 1, b"asked");
        for seq in [0, 1] {
            let mut part = fields("rpc.response", 1, &[0; 70]);
            part[2].1 = seq.into();
            part.push(("last".into(), (seq == 1).into()));
            let bytes = pack(Value::Map(part));
            assert!(bytes.len() <= 128);
            ws.send(Message::binary(bytes)).unwrap();
        }
        expect_close(&mut ws, CloseCode::Protocol);
    });
    let mut wire = Wire::open(client, URI, &own, 128).unwrap();
    assert_eq!(
        wire.call(&own, 1, b"asked").unwrap_err().kind(),
        ErrorKind::InvalidData
    );
    host.join().unwrap();
}

#[test]
fn only_one_unambiguous_map_and_binary_payload() {
    let base = fields("rpc.response", 3, b"bytes");
    for (name, value) in [
        ("id", 3.into()),
        ("last", Value::Nil),
        ("compression", "unexpected".into()),
        ("payload", "text".into()),
        ("seq", (-1).into()),
        ("type", Value::Binary(vec![])),
    ] {
        let mut entries = base.clone();
        if name != "id" {
            entries.retain(|(k, _)| k.as_str() != Some(name));
        }
        entries.push((name.into(), value));
        assert!(Frame::decode(&pack(Value::Map(entries))).is_err(), "{name}");
    }
    assert!(Frame::decode(&pack(Value::Array(vec![]))).is_err());
    assert!(Frame::decode(&pack(Value::Map(base[1..].to_vec()))).is_err());
}

#[test]
fn decoded_limit_is_supplied_by_the_caller() {
    assert_eq!(codec::decoders(), &["zstd"]);
    let frame = Frame {
        kind: "rpc.response".into(),
        id: u64::MAX,
        seq: 0,
        last: Some(true),
        payload: vec![0xff; LIMIT],
    };
    let bytes = frame.encode().unwrap();
    assert!(bytes.len() > LIMIT);
    assert!(codec::decode(&bytes, &[], bytes.len() - 1).is_err());
    assert_eq!(codec::decode(&bytes, &[], bytes.len()).unwrap(), frame);
}

#[test]
fn inbox_completes_only_the_right_waiter_and_discards_unfinished_bytes() {
    let mut inbox = Inbox::default();
    let answer = |id, seq, last, byte| Frame {
        kind: "rpc.response".into(),
        id,
        seq,
        last,
        payload: vec![byte],
    };
    for id in 1..=3 {
        inbox.begin(id).unwrap();
        assert_eq!(inbox.accept(answer(id, 0, Some(false), 0)).unwrap(), None);
    }
    assert_eq!(
        inbox.accept(answer(2, 1, Some(true), 4)).unwrap(),
        Some((2, vec![0, 4]))
    );
    assert_eq!(inbox.closed(), [1, 3]);
    assert!(inbox.accept(answer(1, 1, Some(true), 5)).is_err());
}
