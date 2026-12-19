//! Drive the multiplexed inbox over one TCP WebSocket. The peer reads and writes
//! MessagePack directly, independently of the client's Frame codec.

use host_door_client::ws::{Frame, rpc::Inbox};
use rmpv::Value;
use std::io;
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;
use tungstenite::error::ProtocolError;
use tungstenite::{Error, Message, WebSocket};

type Socket = WebSocket<TcpStream>;

struct Client {
    socket: Socket,
    inbox: Inbox,
}

impl Client {
    fn request(&mut self, id: u64) {
        self.inbox.begin(id).unwrap();
        let request = Frame {
            kind: "rpc.request".into(),
            id,
            seq: 0,
            last: None,
            payload: b"call".to_vec(),
        };
        self.socket
            .send(Message::binary(request.encode().unwrap()))
            .unwrap();
    }

    fn receive(&mut self) -> io::Result<Option<(u64, Vec<u8>)>> {
        let Message::Binary(bytes) = self.socket.read().unwrap() else {
            panic!("expected binary answer")
        };
        self.inbox.accept(Frame::decode(&bytes).unwrap())
    }
}

fn open(ids: &[u64]) -> (Client, Socket) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    for socket in [&stream, &server] {
        socket
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
    }
    let upgrade = thread::spawn(move || tungstenite::accept(server).unwrap());
    let (socket, _) = tungstenite::client("ws://localhost/door", stream).unwrap();
    let mut peer = upgrade.join().unwrap();
    let mut client = Client {
        socket,
        inbox: Inbox::default(),
    };
    for &id in ids {
        client.request(id);
        let Message::Binary(bytes) = peer.read().unwrap() else {
            panic!("expected binary request")
        };
        let request = rmpv::decode::read_value(&mut &bytes[..]).unwrap();
        assert_eq!(request["type"].as_str(), Some("rpc.request"));
        assert_eq!(request["id"].as_u64(), Some(id));
    }
    (client, peer)
}

fn send(peer: &mut Socket, kind: &str, id: u64, seq: u64, last: Option<bool>, payload: &[u8]) {
    let mut fields = vec![
        ("type".into(), kind.into()),
        ("id".into(), id.into()),
        ("seq".into(), seq.into()),
        ("payload".into(), Value::Binary(payload.to_vec())),
    ];
    if let Some(last) = last {
        fields.push(("last".into(), last.into()));
    }
    let mut bytes = Vec::new();
    rmpv::encode::write_value(&mut bytes, &Value::Map(fields)).unwrap();
    peer.send(Message::binary(bytes)).unwrap();
}

#[test]
fn interleaved_answers_finish_in_wire_order_without_subscription_data() {
    let (mut client, mut peer) = open(&[1, 2, 3]);
    send(&mut peer, "rpc.answer", 1, 0, Some(false), &[0xff, 0]);
    send(&mut peer, "rpc.answer", 2, 0, Some(false), &[0x80]);
    send(&mut peer, "sub.data", 1, 1, Some(true), b"not an answer");
    for _ in 0..3 {
        assert_eq!(client.receive().unwrap(), None);
    }

    send(&mut peer, "rpc.answer", 2, 1, Some(true), &[0, 0xfe]);
    assert_eq!(client.receive().unwrap(), Some((2, vec![0x80, 0, 0xfe])));
    send(&mut peer, "rpc.answer", 1, 1, Some(false), &[1]);
    assert_eq!(client.receive().unwrap(), None);
    send(&mut peer, "rpc.answer", 1, 2, Some(true), &[2]);
    assert_eq!(client.receive().unwrap(), Some((1, vec![0xff, 0, 1, 2])));
    send(&mut peer, "rpc.answer", 3, 0, Some(true), &[]);
    assert_eq!(client.receive().unwrap(), Some((3, vec![])));
    assert!(client.inbox.closed().is_empty());
}

#[test]
fn an_unmarked_first_chunk_needs_an_explicit_final_even_after_its_neighbor_finishes() {
    let (mut client, mut peer) = open(&[1, 2]);
    send(&mut peer, "rpc.answer", 1, 0, None, b"a");
    assert_eq!(client.receive().unwrap(), None);
    send(&mut peer, "rpc.answer", 2, 0, Some(true), b"b");
    assert_eq!(client.receive().unwrap(), Some((2, vec![b'b'])));
    send(&mut peer, "rpc.answer", 1, 1, Some(true), b"c");
    assert_eq!(client.receive().unwrap(), Some((1, b"ac".to_vec())));
}

#[test]
fn eof_cancels_all_partial_answers() {
    let (mut client, mut peer) = open(&[1, 2]);
    for id in [1, 2] {
        send(&mut peer, "rpc.answer", id, 0, Some(false), b"partial");
        assert_eq!(client.receive().unwrap(), None);
    }
    drop(peer);
    assert!(matches!(
        client.socket.read(),
        Err(Error::Protocol(ProtocolError::ResetWithoutClosingHandshake))
    ));
    assert_eq!(client.inbox.closed(), [1, 2]);
    assert!(client.inbox.closed().is_empty());
}

#[test]
fn gaps_duplicates_and_nonzero_starts_are_errors() {
    for (prefix, seq) in [(true, 2), (true, 0), (false, 1)] {
        let (mut client, mut peer) = open(&[1]);
        if prefix {
            send(&mut peer, "rpc.answer", 1, 0, Some(false), b"first");
            assert_eq!(client.receive().unwrap(), None);
        }
        send(&mut peer, "rpc.answer", 1, seq, Some(true), b"wrong");
        assert!(client.receive().is_err());
    }
}

#[test]
fn only_registered_ids_can_finish_and_only_once() {
    let (mut client, mut peer) = open(&[1]);
    assert!(client.inbox.begin(1).is_err());
    send(&mut peer, "rpc.answer", 2, 0, Some(true), b"unknown");
    assert!(client.receive().is_err());
    send(&mut peer, "rpc.answer", 1, 0, Some(true), b"ok");
    assert_eq!(client.receive().unwrap(), Some((1, b"ok".to_vec())));
    send(&mut peer, "rpc.answer", 1, 0, Some(true), b"late");
    assert!(client.receive().is_err());
}
