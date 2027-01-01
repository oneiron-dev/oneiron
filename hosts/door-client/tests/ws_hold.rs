#[path = "ws_hold/joins.rs"]
mod joins;
mod peer;
#[path = "ws_hold/subscriptions.rs"]
mod subscriptions;
mod unix;
use core_base::register::Name;
use core_people::Challenge;
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_vault::{ActBody, SignedAct};
use host_door_client::answers::{RawAnswer, raw_call};
use host_door_client::ws::{Frame, Wire};
use host_door_client::{DOOR_VAR, OwnKey};
use peer::*;
use rmpv::Value;
use std::{
    io::{ErrorKind, Read, Write},
    os::unix::net::UnixListener,
    path::Path,
    thread,
};
use tungstenite::{accept_hdr, handshake::server::Request, protocol::frame::coding::CloseCode};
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
    let (unix, requests) = unix::exchange(
        |path| raw_call(path, r#"{"call":"same"}"#),
        |_| Some(std::str::from_utf8(line).unwrap().into()),
    );
    assert_eq!(requests.len(), 1);
    let reached = |reply| match reply {
        RawAnswer::Reached { line, output } => (line, output),
        other => panic!("lost answer: {other:?}"),
    };
    assert_eq!(reached(answer), reached(unix.unwrap()));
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
    let own = OwnKey::in_memory();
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

// A duplicated challenge field must not harvest this key's proof for replay.
#[test]
fn a_challenge_with_a_duplicate_field_gets_no_proof_or_upgrade() {
    let own = OwnKey::in_memory();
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
fn only_one_unambiguous_map_and_binary_payload() {
    let base = fields("rpc.response", 3, 0, b"bytes");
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

/// A lost reply must carry the call's name, or its retry is taken for a new act.
#[test]
fn a_lost_ws_answer_keeps_its_call_name() {
    let own = OwnKey::in_memory();
    let key = own.public();
    let (client, server) = pair();
    let host = thread::spawn(move || {
        let mut ws = peer(server, key, &[]);
        expect(&mut ws, "rpc.request", 5, b"sent");
        // The peer goes away with the request in flight: no answer comes.
    });
    let mut wire = Wire::open(client, URI, &own, LIMIT).unwrap();
    let answer = wire
        .raw_call(&own, 5, "may have committed", b"sent")
        .unwrap();
    assert!(
        matches!(&answer, RawAnswer::NotReached { call } if call == "may have committed"),
        "{answer:?}"
    );
    host.join().unwrap();
}
