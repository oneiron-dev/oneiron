//! Independent RFC 6455 peer. Check the exact HTTP proof and bare MessagePack
//! request instead of using the client's own frame decoder.
mod frame;
use core_base::hex;
use core_people::{Challenge, proof::PURPOSE_CALLER_PROOF};
use core_secret::PublicKey;
pub use frame::*;
use host_door_client::Caller;
use rmpv::Value;
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
    time::Duration,
};
use tungstenite::{
    Message, WebSocket, accept_hdr, handshake::server::Request, protocol::frame::coding::CloseCode,
};
pub const URI: &str = "ws://localhost/door";
pub const LIMIT: usize = 4 * 1024 * 1024;
pub type Peer = WebSocket<TcpStream>;

pub fn pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    for stream in [&client, &server] {
        let limit = Some(Duration::from_secs(10));
        stream.set_read_timeout(limit).unwrap();
        stream.set_write_timeout(limit).unwrap();
    }
    (client, server)
}

pub fn challenge(stream: &mut TcpStream, key: PublicKey) -> Challenge {
    let challenge = Challenge {
        vault: None,
        machine: key.id(),
        nonce: host_door_client::fresh_bytes(),
        at: Default::default(),
    };
    writeln!(stream, "{}", serde_json::to_string(&challenge).unwrap()).unwrap();
    challenge
}

pub fn verify(request: &Request, key: PublicKey, challenge: &Challenge) {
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

pub fn send(peer: &mut Peer, kind: &str, id: u64, payload: &[u8]) {
    let last = (kind == "rpc.response").then_some(true);
    let bytes = envelope(kind, id, 0, last, payload);
    peer.send(Message::binary(bytes)).unwrap();
}

pub fn expect(peer: &mut Peer, kind: &str, id: u64, payload: &[u8]) {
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

pub fn upgrade(mut stream: TcpStream, key: PublicKey) -> Peer {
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

pub fn peer(stream: TcpStream, key: PublicKey, decoders: &[&str]) -> Peer {
    let mut peer = upgrade(stream, key);
    let list = Value::Array(decoders.iter().map(|&name| name.into()).collect());
    send(&mut peer, "hello", 0, &pack(list));
    peer
}

pub fn expect_close(peer: &mut Peer, code: CloseCode) {
    let Message::Close(Some(close)) = peer.read().unwrap() else {
        panic!("expected close")
    };
    assert_eq!(close.code, code);
    let _ = peer.flush();
}
