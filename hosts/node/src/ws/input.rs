//! What the peer sends: envelopes, and among them the calls. A ping is answered here, beside them.

use super::write::socket_error;
use super::{Frame, Wire, closed, invalid};
use std::io::{self, Read, Write};
use tungstenite::protocol::CloseFrame;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Error, Message};

/// The kind of a call, as `host_door_client::ws` sends it.
const REQUEST: &str = "rpc.request";

/// The kind of the app's own ping, and of its answer: the same envelope sent back.
const PING: &str = "ping";

impl<S: Read + Write> Wire<S> {
    /// The next call, or `None` once the peer closed the connection. A ping only asks whether this
    /// end is alive: it goes back as it came and is never handed up, whatever call its id names. An
    /// envelope of any other kind is passed over.
    pub(super) fn next_rpc(&mut self) -> io::Result<Option<Frame>> {
        while let Some(frame) = self.next_frame()? {
            match frame.kind.as_str() {
                REQUEST => return Ok(Some(frame)),
                PING => self.send(&frame)?,
                _ => {}
            }
        }
        Ok(None)
    }

    /// The next envelope, or `None` once the peer closed the connection. Whatever else the peer
    /// sends is `InvalidData` and closes the connection: nothing behind it is read.
    pub(super) fn next_frame(&mut self) -> io::Result<Option<Frame>> {
        let socket = &self.tx.socket;
        // Closed by this end: tungstenite would still read what the peer sent before it knew.
        if socket.can_read() && !socket.can_write() {
            return Err(closed());
        }
        self.read_frame().map_err(|error| self.refuse(error))
    }

    fn read_frame(&mut self) -> io::Result<Option<Frame>> {
        let mut closed_by_peer = false;
        loop {
            match self.tx.socket.read() {
                Ok(Message::Binary(bytes)) => return self.decode(&bytes).map(Some),
                // tungstenite queued the pong, or the reply to a close: the next read sends it.
                Ok(Message::Ping(_) | Message::Pong(_)) => {}
                Ok(Message::Close(_)) => closed_by_peer = true,
                Ok(Message::Text(_) | Message::Frame(_)) => {
                    return Err(invalid("expected a binary WebSocket message"));
                }
                Err(Error::ConnectionClosed) => return Ok(None),
                // A peer that closed and left at once is there no more to take the reply.
                Err(Error::Io(error))
                    if closed_by_peer && error.kind() == io::ErrorKind::BrokenPipe =>
                {
                    return Ok(None);
                }
                Err(error) => return Err(socket_error(error)),
            }
        }
    }

    /// Closes the connection with a protocol error (1002) when `error` is the peer's fault, that
    /// is `InvalidData`, and gives `error` back.
    fn refuse(&mut self, error: io::Error) -> io::Error {
        if error.kind() == io::ErrorKind::InvalidData {
            let close = CloseFrame {
                code: CloseCode::Protocol,
                reason: "".into(),
            };
            // Sent and flushed. A peer already gone cannot be told, and `error` stands as it is.
            let _ = self.tx.socket.send(Message::Close(Some(close)));
        }
        error
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::ws::Limits;
    use host_door_client::ws::{Frame as ClientFrame, rpc::Inbox};
    use proptest::collection::vec;
    use proptest::prelude::*;
    use std::num::NonZeroUsize;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;
    use tungstenite::WebSocket;
    use tungstenite::protocol::Role;

    type Peer = WebSocket<UnixStream>;

    /// One real Linux socket pair, admitted at both ends. A read that finds nothing is `WouldBlock`
    /// at the server's end, so one thread holds a call open and still serves what comes after it.
    fn pair() -> (Peer, Wire<UnixStream>) {
        let (client, server) = UnixStream::pair().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        server.set_nonblocking(true).unwrap();
        let limits = Limits {
            decoded: 1024,
            threshold: 1024,
            chunk: NonZeroUsize::new(64).unwrap(),
        };
        let server = WebSocket::from_raw_socket(server, Role::Server, None);
        let client = WebSocket::from_raw_socket(client, Role::Client, None);
        (client, Wire::new(server, limits, Vec::new()))
    }

    /// The envelope as the door client holds it: the peer writes and reads with its codec.
    fn theirs(frame: &Frame) -> ClientFrame {
        ClientFrame {
            kind: frame.kind.clone(),
            id: frame.id,
            seq: frame.seq,
            last: frame.last,
            payload: frame.payload.clone(),
        }
    }

    fn send(client: &mut Peer, frame: &Frame) {
        let bytes = theirs(frame).encode().unwrap();
        client.send(Message::binary(bytes)).unwrap();
    }

    /// The next envelope the client reads, or `None` once the server answered its close.
    fn read(client: &mut Peer) -> Option<ClientFrame> {
        match client.read().unwrap() {
            Message::Binary(bytes) => Some(ClientFrame::decode(&bytes).unwrap()),
            Message::Close(_) => None,
            other => panic!("expected an app envelope, got {other:?}"),
        }
    }

    /// Hands the stand-in Gate every call that has arrived, until nothing is left to read.
    fn serve(wire: &mut Wire<UnixStream>, gate: &mut Vec<Frame>) {
        loop {
            match wire.next_rpc() {
                Ok(Some(call)) => gate.push(call),
                Ok(None) => return,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return,
                Err(error) => panic!("{error}"),
            }
        }
    }

    #[test]
    fn ws_server_ping_never_enters_the_gate_public() {
        let (mut client, mut wire) = pair();
        let mut waiting = Inbox::default();
        waiting.begin(7).unwrap();
        let call = Frame {
            kind: "rpc.request".into(),
            id: 7,
            payload: b"slow".to_vec(),
            ..Frame::default()
        };
        send(&mut client, &call);
        // The Gate takes the call, and its answer is held back.
        let mut gate = Vec::new();
        serve(&mut wire, &mut gate);
        assert_eq!(gate, [call.clone()]);

        // In all but its kind this ping is the final answer to the held call.
        let ping = Frame {
            kind: "ping".into(),
            id: 7,
            seq: 0,
            last: Some(true),
            payload: vec![0x00, 0xff, 0x0a, 0x80],
        };
        send(&mut client, &ping);
        serve(&mut wire, &mut gate);
        let echo = read(&mut client).unwrap();
        assert_eq!(echo, theirs(&ping));
        assert_eq!(waiting.accept(echo).unwrap(), None);

        // Only the call's own answer completes it, and the Gate was called once in all.
        wire.reply(7, b"late").unwrap();
        let answer = read(&mut client).unwrap();
        assert_eq!(waiting.accept(answer).unwrap(), Some((7, b"late".to_vec())));
        assert_eq!(gate, [call]);
    }

    /// Envelopes of the kinds a peer may send, and of a word that only resembles a ping.
    fn envelopes() -> impl Strategy<Value = Frame> {
        let kinds = ["rpc.request", "ping", "rpc.response", "event", "Ping"];
        (
            proptest::sample::select(kinds.to_vec()),
            any::<u64>(),
            any::<u64>(),
            any::<Option<bool>>(),
            vec(any::<u8>(), 0..48),
        )
            .prop_map(|(kind, id, seq, last, payload)| Frame {
                kind: kind.into(),
                id,
                seq,
                last,
                payload,
            })
    }

    proptest! {
        // In any order and under any ids: calls alone go up, pings alone come back, each as sent.
        #[test]
        fn calls_alone_go_up_and_pings_alone_come_back(sent in vec(envelopes(), 0..12)) {
            let (mut client, mut wire) = pair();
            for frame in &sent {
                send(&mut client, frame);
            }
            client.close(None).unwrap();
            let mut gate = Vec::new();
            serve(&mut wire, &mut gate);
            let echoes: Vec<ClientFrame> = std::iter::from_fn(|| read(&mut client)).collect();

            let of = |kind: &'static str| sent.iter().filter(move |frame| frame.kind == kind);
            let calls: Vec<Frame> = of("rpc.request").cloned().collect();
            let pings: Vec<ClientFrame> = of("ping").map(theirs).collect();
            prop_assert_eq!(gate, calls);
            prop_assert_eq!(echoes, pings);
        }
    }
}
