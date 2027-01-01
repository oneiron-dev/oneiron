//! The pump: calls in, answers out, on one connection.

use super::write::socket_error;
use super::{Frame, Wire, closed, invalid};
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak, mpsc};
use tungstenite::Error;
use tungstenite::protocol::CloseFrame;
use tungstenite::protocol::frame::coding::CloseCode;

impl<S: Read + Write> Wire<S> {
    /// Serves calls until the peer closes the connection. The route is the caller's table: it
    /// takes each call and gives the bytes of its answer, which go back under the call's id.
    /// Envelopes that are not calls never reach it.
    pub fn pump(&mut self, mut route: impl FnMut(&Frame) -> io::Result<Vec<u8>>) -> io::Result<()> {
        while let Some(call) = self.next_rpc()? {
            let answer = route(&call)?;
            self.reply(call.id, &answer)?;
        }
        Ok(())
    }
}

impl<S: Socket> Wire<S> {
    /// Serves calls until the peer closes the connection, many at a time. The queue passes the
    /// bytes of each call and the way back for its answer on to the loop that does the work, and
    /// does not wait for the answer. Answers go out as they come, each under its call's id: a slow
    /// call holds back none of the others. This pump alone reads and writes the socket. Behind the
    /// connection's last answer ([`Answer::last`]) it closes the connection itself.
    pub fn pump_queued<A: Into<Answer> + 'static>(
        &mut self,
        mut queue: impl FnMut(Vec<u8>, Complete<A>) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut route = Route::new()?;
        let mut nonblocking = false;
        loop {
            let mut wrote = false;
            loop {
                match route.ready() {
                    Ok(Some((id, answer))) => {
                        if nonblocking {
                            self.tx.socket.get_ref().nonblocking(false)?;
                            nonblocking = false;
                        }
                        self.reply_buffered(id, &answer)?;
                        wrote = true;
                        if route.over {
                            self.tx.flush()?;
                            let policy = CloseFrame {
                                code: CloseCode::Policy,
                                reason: "".into(),
                            };
                            // Queues the close and flushes it before it returns.
                            return self.tx.socket.close(Some(policy)).map_err(socket_error);
                        }
                    }
                    Ok(None) => break,
                    Err(err) => {
                        if wrote {
                            let _ = self.tx.flush();
                        }
                        return Err(err);
                    }
                }
            }
            if wrote {
                self.tx.flush()?;
            }
            match self.input(&mut nonblocking)? {
                Input::Call(call) => route.submit(call, &mut queue)?,
                Input::Nothing => route.wait(self.tx.socket.get_ref().as_raw_fd())?,
                Input::Closed => return Ok(()),
            }
        }
    }

    /// What the peer sent, as far as it is here. The read does not wait, not even for the rest of
    /// a message that has begun: an answer may be ready first.
    fn input(&mut self, nonblocking: &mut bool) -> io::Result<Input> {
        if !*nonblocking {
            self.tx.socket.get_ref().nonblocking(true)?;
            *nonblocking = true;
        }
        let call = self.next_rpc();
        match call {
            Ok(Some(call)) => return Ok(Input::Call(call)),
            Ok(None) => {
                self.tx.socket.get_ref().nonblocking(false)?;
                *nonblocking = false;
                return Ok(Input::Closed);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                self.tx.socket.get_ref().nonblocking(false)?;
                *nonblocking = false;
            }
            Err(error) => {
                let _ = self.tx.socket.get_ref().nonblocking(false);
                *nonblocking = false;
                return Err(error);
            }
        }
        // The read answers a ping or a close itself, but only as far as the socket takes it at
        // once. The rest goes out now: the peer may send nothing more until it has it.
        match self.tx.socket.flush() {
            Ok(()) if self.rx.closing => Ok(Input::Closed),
            Ok(()) => Ok(Input::Nothing),
            Err(Error::ConnectionClosed) => Ok(Input::Closed),
            Err(Error::Io(error))
                if self.rx.closing
                    && matches!(
                        error.kind(),
                        io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
                    ) =>
            {
                Ok(Input::Closed)
            }
            Err(error) => Err(socket_error(error)),
        }
    }
}

enum Input {
    Call(Frame),
    /// No whole message yet.
    Nothing,
    Closed,
}

/// A connected socket whose reads and writes can be told not to wait.
pub trait Socket: Read + Write + AsRawFd {
    fn nonblocking(&self, on: bool) -> io::Result<()>;
}

impl Socket for UnixStream {
    fn nonblocking(&self, on: bool) -> io::Result<()> {
        self.set_nonblocking(on)
    }
}

impl Socket for TcpStream {
    fn nonblocking(&self, on: bool) -> io::Result<()> {
        self.set_nonblocking(on)
    }
}

/// Takes the answer of one call back to the connection the call came on, under its id. It never
/// waits; an error says that the connection is closed. Dropped uncalled, it ends the connection,
/// as a line dropped at the Unix door does: the caller is not left waiting. It takes the answer's
/// bytes, or an [`Answer`] where one may be the connection's last.
pub type Complete<A = Vec<u8>> = Box<dyn FnOnce(A) -> io::Result<()> + Send>;

/// The answer to one call, and whether it is the connection's last.
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    bytes: Vec<u8>,
    last: bool,
    closed_subs: Vec<(u64, u64)>,
}

impl Answer {
    /// The connection's last answer: it goes out whole, as every other, and behind it the close, as
    /// the server's policy (1008). No call is read after it, and none that is open is answered.
    pub fn last(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            last: true,
            closed_subs: Vec::new(),
        }
    }

    /// An answer that also releases tentative subscription `(id, generation)` reservations that did
    /// not stay open (e.g., refused or aborted inline subscriptions inside an `rpc.batch`).
    pub fn with_closed_subs(bytes: Vec<u8>, last: bool, closed_subs: Vec<(u64, u64)>) -> Self {
        Self {
            bytes,
            last,
            closed_subs,
        }
    }

    #[cfg(test)]
    pub(super) fn into_parts(self) -> (Vec<u8>, bool) {
        (self.bytes, self.last)
    }

    pub(super) fn into_full_parts(self) -> (Vec<u8>, bool, Vec<(u64, u64)>) {
        (self.bytes, self.last, self.closed_subs)
    }
}

impl From<Vec<u8>> for Answer {
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            last: false,
            closed_subs: Vec::new(),
        }
    }
}

/// The end of one call: its id and its answer, or none when its [`Complete`] was dropped.
type Done = (u64, Option<Answer>);

/// The calls of one connection that have no answer yet.
pub(super) struct Route {
    pending: HashSet<u64>,
    done: mpsc::Receiver<Done>,
    buffered: Option<Done>,
    wake: UnixStream,
    back: Arc<Back>,
    /// Whether the answer that [`Route::ready`] gave last is the connection's last one.
    over: bool,
}

/// Where the calls of one connection end: each end, then a coalesced byte that wakes the pump.
struct Back {
    done: mpsc::Sender<Done>,
    waker: UnixStream,
    woken: AtomicBool,
}

impl Route {
    pub(super) fn new() -> io::Result<Self> {
        let (send, done) = mpsc::channel();
        let (wake, waker) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        waker.set_nonblocking(true)?;
        Ok(Self {
            pending: HashSet::new(),
            done,
            buffered: None,
            wake,
            back: Arc::new(Back {
                done: send,
                waker,
                woken: AtomicBool::new(false),
            }),
            over: false,
        })
    }

    /// Hands one call to the queue, once. An id whose call has no answer yet is refused: two
    /// answers under one id could not be told apart. Only calls come here ([`Wire::next_rpc`]), so
    /// the same number in another kind of envelope is no use of the id.
    pub(super) fn submit<A: Into<Answer> + 'static>(
        &mut self,
        call: Frame,
        queue: &mut impl FnMut(Vec<u8>, Complete<A>) -> io::Result<()>,
    ) -> io::Result<()> {
        if !self.pending.insert(call.id) {
            return Err(invalid("RPC already pending"));
        }
        let mut reply = Reply {
            id: call.id,
            back: Arc::downgrade(&self.back),
        };
        let complete = move |answer: A| reply.end(Some(answer.into()));
        queue(call.payload, Box::new(complete))
    }

    /// The next answer that came and the id it goes back under, which is free again.
    pub(super) fn ready(&mut self) -> io::Result<Option<(u64, Vec<u8>)>> {
        let Some((id, answer)) = self.buffered.take().or_else(|| self.done.try_recv().ok()) else {
            return Ok(None);
        };
        self.pending.remove(&id);
        let dropped = || io::Error::new(io::ErrorKind::BrokenPipe, "RPC dropped unanswered");
        let answer = answer.ok_or_else(dropped)?;
        self.over = answer.last;
        Ok(Some((id, answer.bytes)))
    }

    /// Waits until the socket has something to read or a call ended.
    #[allow(unsafe_code)] // one call of the C library on an array this function holds
    fn wait(&mut self, socket: RawFd) -> io::Result<()> {
        while self.back.woken.swap(false, Ordering::SeqCst) {
            while self.wake.read(&mut [0; 64]).is_ok() {}
            if self.buffered.is_some() {
                return Ok(());
            }
            if let Ok(item) = self.done.try_recv() {
                self.buffered = Some(item);
                return Ok(());
            }
        }
        let mut fds = [socket, self.wake.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // SAFETY: `fds` holds two initialized entries and lives across the call.
        while unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) } < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
        // Each end was sent before its byte, so `ready` finds every one of them.
        if fds[1].revents != 0 {
            while self.wake.read(&mut [0; 64]).is_ok() {}
        }
        Ok(())
    }
}

/// One call until its end.
struct Reply {
    id: u64,
    /// Taken by the end, so that there is one. Weak: a call that outlives its connection keeps
    /// nothing of it open.
    back: Weak<Back>,
}

impl Reply {
    fn end(&mut self, answer: Option<Answer>) -> io::Result<()> {
        let back = std::mem::take(&mut self.back)
            .upgrade()
            .ok_or_else(closed)?;
        back.done.send((self.id, answer)).map_err(|_| closed())?;
        if !back.woken.swap(true, Ordering::SeqCst) {
            match (&back.waker).write(&[0]) {
                // So many bytes wait there that the pump wakes without this one.
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
                woken => woken.map(|_| ()),
            }
        } else {
            Ok(())
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        let _ = self.end(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ws::Limits;
    use host_door_client::ws::Frame as ClientFrame;
    use proptest::prelude::*;
    use std::collections::BTreeMap;
    use std::num::NonZeroUsize;
    use std::thread::{self, JoinHandle};
    use std::time::Duration;
    use tungstenite::error::ProtocolError;
    use tungstenite::protocol::Role;
    use tungstenite::protocol::frame::Frame as Fragment;
    use tungstenite::protocol::frame::coding::{Data, OpCode};
    use tungstenite::{Message, WebSocket};

    type Peer = WebSocket<UnixStream>;
    type Calls = mpsc::Receiver<(Vec<u8>, Complete)>;

    /// How long a test waits for what a broken pump never sends.
    const WAIT: Duration = Duration::from_secs(10);

    /// One real socket pair, both ends admitted here: no listener and no authenticator.
    fn pair() -> (Peer, Wire<UnixStream>) {
        let (client, server) = UnixStream::pair().unwrap();
        client.set_read_timeout(Some(WAIT)).unwrap();
        let limits = Limits {
            decoded: Some(1024),
            threshold: 1024,
            chunk: NonZeroUsize::new(64).unwrap(),
        };
        let client = WebSocket::from_raw_socket(client, Role::Client, None);
        let server = WebSocket::from_raw_socket(server, Role::Server, None);
        (client, Wire::new(server, limits, Vec::new()))
    }

    /// The pump on its own thread. The test stands in for the host's loop: it takes the calls and
    /// ends each when it likes.
    fn serve(mut wire: Wire<UnixStream>) -> (Calls, JoinHandle<io::Result<()>>) {
        let (send, calls) = mpsc::channel();
        let queue = move |call, complete| send.send((call, complete)).map_err(|_| closed());
        (calls, thread::spawn(move || wire.pump_queued(queue)))
    }

    /// An envelope as the door client writes it.
    fn envelope(kind: &str, id: u64, payload: &[u8]) -> Vec<u8> {
        let frame = ClientFrame {
            kind: kind.into(),
            id,
            seq: 0,
            last: None,
            payload: payload.to_vec(),
        };
        frame.encode().unwrap()
    }

    fn send(client: &mut Peer, kind: &str, id: u64, payload: &[u8]) {
        let bytes = envelope(kind, id, payload);
        client.send(Message::binary(bytes)).unwrap();
    }

    /// The next message the client reads is the whole answer to the call `id`.
    fn answered(client: &mut Peer, id: u64, payload: &[u8]) {
        let message = client.read().unwrap();
        let Message::Binary(bytes) = message else {
            panic!("expected a binary answer, got {message:?}");
        };
        let expected = ClientFrame {
            kind: "rpc.response".into(),
            id,
            seq: 0,
            last: Some(true),
            payload: payload.to_vec(),
        };
        assert_eq!(ClientFrame::decode(&bytes).unwrap(), expected);
    }

    #[test]
    fn ws_server_route_overlapping_replies_by_id_public() {
        let (mut client, wire) = pair();
        let (calls, server) = serve(wire);

        send(&mut client, "rpc.request", 71, b"slow");
        let (slow, finish_slow) = calls.recv_timeout(WAIT).unwrap();
        assert_eq!(slow, b"slow");
        // The same number in another family is no second use of the pending id.
        send(&mut client, "event", 71, b"no call");
        send(&mut client, "rpc.request", 12, b"fast");
        let (fast, finish_fast) = calls.recv_timeout(WAIT).unwrap();
        assert_eq!(fast, b"fast");

        // Both calls are pending on the one connection. The second answer is read before the first
        // is given.
        finish_fast(b"to fast".to_vec()).unwrap();
        answered(&mut client, 12, b"to fast");
        finish_slow(b"to slow".to_vec()).unwrap();
        answered(&mut client, 71, b"to slow");

        // An answered id is free again, and a call still pending at the close has no way back.
        send(&mut client, "rpc.request", 12, b"open");
        let (open, finish_open) = calls.recv_timeout(WAIT).unwrap();
        assert_eq!(open, b"open");
        client.close(None).unwrap();
        assert!(matches!(client.read().unwrap(), Message::Close(_)));
        server.join().unwrap().unwrap();
        assert!(finish_open(b"late".to_vec()).is_err());
    }

    #[test]
    fn an_answer_goes_out_while_the_peer_is_inside_its_next_message() {
        let (mut client, wire) = pair();
        let (calls, _server) = serve(wire);
        send(&mut client, "rpc.request", 1, b"one");
        let (_, finish) = calls.recv_timeout(WAIT).unwrap();

        let two = envelope("rpc.request", 2, b"two");
        let (head, tail) = two.split_at(two.len() / 2);
        let part = |bytes: &[u8], code, last| {
            Message::Frame(Fragment::message(bytes.to_vec(), OpCode::Data(code), last))
        };
        client.send(part(head, Data::Binary, false)).unwrap();
        // The pong shows that the pump has read this far before the answer is given.
        client.send(Message::Ping(vec![9].into())).unwrap();
        assert_eq!(client.read().unwrap(), Message::Pong(vec![9].into()));
        finish(b"to one".to_vec()).unwrap();
        answered(&mut client, 1, b"to one");

        client.send(part(tail, Data::Continue, true)).unwrap();
        assert_eq!(calls.recv_timeout(WAIT).unwrap().0, b"two");
    }

    #[test]
    fn a_pong_that_found_the_socket_full_goes_out_once_the_peer_reads() {
        let (mut client, mut wire) = pair();
        let event = Frame {
            kind: "event".into(),
            payload: vec![0; 512],
            ..Frame::default()
        };
        // The envelope that finds the socket full stays with the writer.
        let mut unread = 1;
        wire.tx.socket.get_ref().set_nonblocking(true).unwrap();
        while wire.send(&event).is_ok() {
            unread += 1;
        }
        client.send(Message::Ping(vec![9].into())).unwrap();
        send(&mut client, "rpc.request", 1, b"");
        let (calls, _server) = serve(wire);
        // The call shows that the pump has read the ping before it.
        let _pending = calls.recv_timeout(WAIT).unwrap();

        for _ in 0..unread {
            assert!(client.read().unwrap().is_binary());
        }
        assert_eq!(client.read().unwrap(), Message::Pong(vec![9].into()));
    }

    #[test]
    fn a_call_dropped_unanswered_ends_the_connection() {
        let (mut client, wire) = pair();
        let (calls, server) = serve(wire);
        send(&mut client, "rpc.request", 1, b"");
        drop(calls.recv_timeout(WAIT).unwrap());
        assert!(matches!(
            client.read(),
            Err(Error::Protocol(ProtocolError::ResetWithoutClosingHandshake))
        ));
        let error = server.join().unwrap().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn buffered_answer_flushes_before_dropped_call_ends_connection() {
        let (mut client, mut wire) = pair();
        let server = thread::spawn(move || {
            let mut first: Option<Complete> = None;
            wire.pump_queued(move |payload, complete: Complete| {
                if first.is_none() {
                    assert_eq!(payload, b"first");
                    first = Some(complete);
                } else {
                    assert_eq!(payload, b"second");
                    let finish_first = first.take().expect("first call staged");
                    finish_first(b"answer-one".to_vec())?;
                    drop(complete);
                }
                Ok(())
            })
        });

        send(&mut client, "rpc.request", 1, b"first");
        send(&mut client, "rpc.request", 2, b"second");

        answered(&mut client, 1, b"answer-one");
        assert!(matches!(
            client.read(),
            Err(Error::Protocol(ProtocolError::ResetWithoutClosingHandshake))
        ));
        let error = server.join().unwrap().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }

    /// Behind the connection's last answer comes the close. What was answered before it goes out
    /// before it, and a call that is still open has no way back.
    #[test]
    fn the_last_answer_goes_out_and_the_connection_is_closed_behind_it() {
        let (mut client, mut wire) = pair();
        let (send_on, calls) = mpsc::channel();
        let server = thread::spawn(move || {
            wire.pump_queued(|call, complete: Complete<Answer>| {
                send_on.send((call, complete)).map_err(|_| closed())
            })
        });
        for id in [1, 2, 3] {
            send(&mut client, "rpc.request", id, b"");
        }
        let [first, second, open] = [(); 3].map(|()| calls.recv_timeout(WAIT).unwrap().1);
        first(b"to one".to_vec().into()).unwrap();
        second(Answer::last(b"no more".to_vec())).unwrap();
        answered(&mut client, 1, b"to one");
        answered(&mut client, 2, b"no more");
        let Message::Close(Some(close)) = client.read().unwrap() else {
            panic!("expected the close");
        };
        assert_eq!(close.code, CloseCode::Policy);
        server.join().unwrap().unwrap();
        assert!(open(b"late".to_vec().into()).is_err());
    }

    /// A peer that closes and leaves at once, as the door's client does, has closed the connection:
    /// that the reply to its close finds nobody is no fault of the connection.
    #[test]
    fn a_peer_that_closes_and_leaves_at_once_has_closed_the_connection() {
        let (mut client, wire) = pair();
        client.close(None).unwrap();
        drop(client);
        let (_calls, server) = serve(wire);
        server.join().unwrap().unwrap();
    }

    proptest! {
        // Two connections use the same few ids: calls overlap, and end in any order.
        #[test]
        fn an_answer_goes_back_once_under_its_own_id_on_its_own_connection(
            steps in proptest::collection::vec((0..2usize, 0..3u64), 1..32),
        ) {
            let mut routes = [Route::new().unwrap(), Route::new().unwrap()];
            let mut pending = BTreeMap::<_, (u8, Complete)>::new();
            for (n, (at, id)) in (0..).zip(steps) {
                let call = Frame { id, payload: vec![n], ..Frame::default() };
                let mut queued = Vec::new();
                let taken = routes[at].submit(call, &mut |call, complete| {
                    queued.push((call, complete));
                    Ok(())
                });
                if let Some((first, finish)) = pending.remove(&(at, id)) {
                    // A pending id is refused and not queued again; its own call still ends well.
                    prop_assert!(taken.is_err() && queued.is_empty());
                    finish(vec![first]).unwrap();
                    prop_assert_eq!(routes[1 - at].ready().unwrap(), None);
                    prop_assert_eq!(routes[at].ready().unwrap(), Some((id, vec![first])));
                    prop_assert_eq!(routes[at].ready().unwrap(), None);
                } else {
                    prop_assert!(taken.is_ok() && queued.len() == 1);
                    let (call, finish) = queued.remove(0);
                    prop_assert_eq!(call, [n]);
                    pending.insert((at, id), (n, finish));
                }
            }
        }
    }
}
