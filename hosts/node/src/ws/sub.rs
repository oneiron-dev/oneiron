//! Multiplexed door pump: concurrent RPC calls and live subscriptions on one WebSocket wire.
//!
//! Keeps RPC call IDs and subscription IDs in two completely separate namespaces (`pending_rpc`
//! vs `active_subs`), funnels both `sub.data` pushes and `rpc.response` completions through one
//! FIFO outbound queue so causal order on the committing connection holds by construction, and
//! coalesces superseded `sub.data` answers in place when a newer answer is ready before an older
//! one leaves.

use super::input::DoorFrame;
use super::route::{Answer, Complete, Socket};
use super::write::socket_error;
use super::{Frame, Wire, closed, invalid};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak, mpsc};
use tungstenite::Error;
use tungstenite::protocol::CloseFrame;
use tungstenite::protocol::frame::coding::CloseCode;

/// Callbacks for one admitted WebSocket connection served by [`Wire::pump_door`].
pub trait DoorHandler {
    fn on_rpc(&mut self, payload: Vec<u8>, complete: Complete<Answer>) -> io::Result<()>;
    fn on_sub_open(
        &mut self,
        id: u64,
        generation: u64,
        payload: Vec<u8>,
        sink: Sink,
    ) -> io::Result<()>;
    fn on_sub_close(&mut self, id: u64, generation: u64) -> io::Result<()>;
    fn on_close(&mut self);
}

/// Handle held by the door loop to push `sub.data` answers onto one connection's single ordered
/// outbound queue (shared with its RPC `Complete` callbacks).
#[derive(Clone)]
pub struct Sink {
    back: Weak<Back>,
}

impl Sink {
    /// Enqueues one whole `sub.data` answer for `(id, generation)`. Returns `Err(UnexpectedEof)` once the
    /// connection has closed.
    pub fn push_sub(
        &self,
        id: u64,
        generation: u64,
        bytes: Vec<u8>,
        keep_open: bool,
        end_connection: bool,
    ) -> io::Result<()> {
        let back = self.back.upgrade().ok_or_else(closed)?;
        back.send(Outbound::SubData {
            id,
            generation,
            bytes,
            keep_open,
            end_connection,
        })
    }

    /// True while the connection's pump is still alive.
    pub fn is_open(&self) -> bool {
        self.back.strong_count() > 0
    }
}

enum Outbound {
    RpcResponse {
        id: u64,
        answer: Option<Answer>,
    },
    SubData {
        id: u64,
        generation: u64,
        bytes: Vec<u8>,
        keep_open: bool,
        end_connection: bool,
    },
}

struct Back {
    out: mpsc::Sender<Outbound>,
    waker: UnixStream,
    /// Coalesces concurrent wake writes into one kernel write per pump wakeup cycle.
    woken: AtomicBool,
}

impl Back {
    fn send(&self, item: Outbound) -> io::Result<()> {
        self.out.send(item).map_err(|_| closed())?;
        if !self.woken.swap(true, Ordering::SeqCst) {
            match (&self.waker).write(&[0]) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
                woken => woken.map(|_| ()),
            }
        } else {
            Ok(())
        }
    }
}

struct RpcReply {
    id: u64,
    back: Weak<Back>,
}

impl RpcReply {
    fn end(&mut self, answer: Option<Answer>) -> io::Result<()> {
        let back = std::mem::take(&mut self.back)
            .upgrade()
            .ok_or_else(closed)?;
        back.send(Outbound::RpcResponse {
            id: self.id,
            answer,
        })
    }
}

impl Drop for RpcReply {
    fn drop(&mut self) {
        if self.back.strong_count() > 0 {
            let _ = self.end(None);
        }
    }
}

struct DoorRoute {
    /// Separate namespace for in-flight `rpc.request` IDs.
    pending_rpc: HashSet<u64>,
    /// Separate namespace for open `sub.open` IDs mapped to their monotonic generation token.
    active_subs: HashMap<u64, u64>,
    next_generation: u64,
    out: mpsc::Receiver<Outbound>,
    queue: VecDeque<Outbound>,
    /// Total items popped from `queue`, enabling O(1) slot lookup in `queued_subs`.
    popped: u64,
    /// Maps queued `(sub_id, generation)` to its monotonic slot index (`popped + queue_idx`)
    /// for O(1) in-place coalescing while preserving FIFO causal order before `RpcResponse`.
    queued_subs: HashMap<(u64, u64), u64>,
    wake: UnixStream,
    back: Arc<Back>,
}

impl DoorRoute {
    fn new() -> io::Result<Self> {
        let (out_tx, out_rx) = mpsc::channel();
        let (wake, waker) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        waker.set_nonblocking(true)?;
        Ok(Self {
            pending_rpc: HashSet::new(),
            active_subs: HashMap::new(),
            next_generation: 1,
            out: out_rx,
            queue: VecDeque::new(),
            popped: 0,
            queued_subs: HashMap::new(),
            wake,
            back: Arc::new(Back {
                out: out_tx,
                waker,
                woken: AtomicBool::new(false),
            }),
        })
    }

    fn sink(&self) -> Sink {
        Sink {
            back: Arc::downgrade(&self.back),
        }
    }

    fn submit_rpc(&mut self, call: Frame, handler: &mut impl DoorHandler) -> io::Result<()> {
        if !self.pending_rpc.insert(call.id) {
            return Err(invalid("RPC already pending"));
        }
        let mut reply = RpcReply {
            id: call.id,
            back: Arc::downgrade(&self.back),
        };
        let complete: Complete<Answer> = Box::new(move |answer: Answer| reply.end(Some(answer)));
        handler.on_rpc(call.payload, complete)
    }

    fn submit_sub_open(&mut self, frame: Frame, handler: &mut impl DoorHandler) -> io::Result<()> {
        if self.active_subs.contains_key(&frame.id) {
            return Err(invalid("subscription already open"));
        }
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1);
        self.active_subs.insert(frame.id, generation);
        handler.on_sub_open(frame.id, generation, frame.payload, self.sink())
    }

    fn submit_sub_close(&mut self, frame: Frame, handler: &mut impl DoorHandler) -> io::Result<()> {
        if let Some(generation) = self.active_subs.remove(&frame.id) {
            // Release payload immediately in O(1) without shifting indices; `pop_outbound` skips
            // entries whose `(id, generation)` is no longer active.
            if let Some(abs) = self.queued_subs.remove(&(frame.id, generation))
                && let Some(Outbound::SubData {
                    bytes,
                    keep_open,
                    end_connection,
                    ..
                }) = self.queue.get_mut((abs - self.popped) as usize)
            {
                *bytes = Vec::new();
                *keep_open = false;
                *end_connection = false;
            }
            handler.on_sub_close(frame.id, generation)?;
        }
        Ok(())
    }

    fn pop_outbound(&mut self) -> Option<Outbound> {
        let item = self.queue.pop_front()?;
        self.popped += 1;
        if let Outbound::SubData { id, generation, .. } = &item {
            self.queued_subs.remove(&(*id, *generation));
        }
        Some(item)
    }

    /// Pulls all ready outbound items from the channel, dropping stale `SubData` for closed
    /// generations and coalescing superseded `SubData` in O(1) in place so causal order before any
    /// following `RpcResponse` is preserved.
    fn drain_ready(&mut self) {
        while let Ok(item) = self.out.try_recv() {
            match item {
                Outbound::SubData {
                    id,
                    generation,
                    bytes,
                    keep_open,
                    end_connection,
                } => {
                    if self.active_subs.get(&id) != Some(&generation) {
                        continue;
                    }
                    if let Some(&abs) = self.queued_subs.get(&(id, generation))
                        && let Some(Outbound::SubData {
                            bytes: old_bytes,
                            keep_open: old_keep,
                            end_connection: old_end,
                            ..
                        }) = self.queue.get_mut((abs - self.popped) as usize)
                    {
                        *old_bytes = bytes;
                        *old_keep = keep_open;
                        *old_end = end_connection;
                    } else {
                        let abs = self.popped + self.queue.len() as u64;
                        self.queue.push_back(Outbound::SubData {
                            id,
                            generation,
                            bytes,
                            keep_open,
                            end_connection,
                        });
                        self.queued_subs.insert((id, generation), abs);
                    }
                }
                rpc @ Outbound::RpcResponse { .. } => self.queue.push_back(rpc),
            }
        }
    }

    #[allow(unsafe_code)] // one libc::poll call on a stack-allocated two-element pollfd array
    fn wait(&mut self, socket: RawFd) -> io::Result<()> {
        // Loop until `woken` is observed `false` so no concurrent `Back::send` (even a stale
        // `SubData` discarded by `drain_ready`) can leave `woken == true` with an empty wake pipe
        // before entering `poll`.
        while self.back.woken.swap(false, Ordering::SeqCst) {
            while self.wake.read(&mut [0u8; 64]).is_ok() {}
            self.drain_ready();
            if !self.queue.is_empty() {
                return Ok(());
            }
        }
        let mut fds = [socket, self.wake.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // SAFETY: `fds` holds two initialized entries valid for the duration of `poll`.
        while unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) } < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
        if fds[1].revents != 0 {
            while self.wake.read(&mut [0u8; 64]).is_ok() {}
        }
        Ok(())
    }
}

enum DoorInput {
    Frame(DoorFrame),
    Nothing,
    Closed,
}

struct CloseGuard<'a, H: DoorHandler> {
    handler: &'a mut H,
}

impl<H: DoorHandler> Drop for CloseGuard<'_, H> {
    fn drop(&mut self) {
        self.handler.on_close();
    }
}

impl<S: Socket> Wire<S> {
    /// Serves concurrent RPC calls and live subscriptions on one admitted WebSocket until the peer
    /// closes it or this end closes it on policy (revoked key).
    pub fn pump_door<H: DoorHandler>(&mut self, handler: &mut H) -> io::Result<()> {
        let guard = CloseGuard { handler };
        let mut route = DoorRoute::new()?;
        let mut nonblocking = false;
        loop {
            route.drain_ready();
            let mut wrote = false;
            while let Some(item) = route.pop_outbound() {
                if nonblocking {
                    self.tx.socket.get_ref().nonblocking(false)?;
                    nonblocking = false;
                }
                match item {
                    Outbound::RpcResponse { id, answer } => {
                        route.pending_rpc.remove(&id);
                        let answer = answer.ok_or_else(|| {
                            io::Error::new(io::ErrorKind::BrokenPipe, "RPC dropped unanswered")
                        })?;
                        let (bytes, last) = answer.into_parts();
                        self.reply_buffered(id, &bytes)?;
                        wrote = true;
                        if last {
                            self.tx.flush()?;
                            return self.close_policy();
                        }
                    }
                    Outbound::SubData {
                        id,
                        generation,
                        bytes,
                        keep_open,
                        end_connection,
                    } => {
                        if route.active_subs.get(&id) == Some(&generation) {
                            if !keep_open {
                                route.active_subs.remove(&id);
                            }
                            self.send_sub_data_buffered(id, &bytes)?;
                            wrote = true;
                            if end_connection {
                                self.tx.flush()?;
                                return self.close_policy();
                            }
                        }
                    }
                }
                route.drain_ready();
            }
            if wrote {
                self.tx.flush()?;
            }
            match self.door_input(&mut nonblocking)? {
                DoorInput::Frame(DoorFrame::Rpc(call)) => {
                    route.submit_rpc(call, guard.handler)?;
                }
                DoorInput::Frame(DoorFrame::SubOpen(frame)) => {
                    route.submit_sub_open(frame, guard.handler)?;
                }
                DoorInput::Frame(DoorFrame::SubClose(frame)) => {
                    route.submit_sub_close(frame, guard.handler)?;
                }
                DoorInput::Frame(DoorFrame::Ping(frame)) => {
                    if nonblocking {
                        self.tx.socket.get_ref().nonblocking(false)?;
                        nonblocking = false;
                    }
                    self.send(&frame)?;
                }
                DoorInput::Nothing => route.wait(self.tx.socket.get_ref().as_raw_fd())?,
                DoorInput::Closed => return Ok(()),
            }
        }
    }

    fn close_policy(&mut self) -> io::Result<()> {
        let policy = CloseFrame {
            code: CloseCode::Policy,
            reason: "".into(),
        };
        self.tx.socket.close(Some(policy)).map_err(socket_error)
    }

    fn door_input(&mut self, nonblocking: &mut bool) -> io::Result<DoorInput> {
        if !*nonblocking {
            self.tx.socket.get_ref().nonblocking(true)?;
            *nonblocking = true;
        }
        let next = self.next_door_frame();
        match next {
            Ok(Some(frame)) => return Ok(DoorInput::Frame(frame)),
            Ok(None) => {
                self.tx.socket.get_ref().nonblocking(false)?;
                *nonblocking = false;
                return Ok(DoorInput::Closed);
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
        match self.tx.socket.flush() {
            Ok(()) if self.rx.closing => Ok(DoorInput::Closed),
            Ok(()) => Ok(DoorInput::Nothing),
            Err(Error::ConnectionClosed) => Ok(DoorInput::Closed),
            Err(Error::Io(error))
                if self.rx.closing
                    && matches!(
                        error.kind(),
                        io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
                    ) =>
            {
                Ok(DoorInput::Closed)
            }
            Err(error) => Err(socket_error(error)),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::ws::Limits;
    use host_door_client::ws::Frame as ClientFrame;
    use proptest::prelude::*;
    use std::num::NonZeroUsize;
    use std::thread;
    use std::time::Duration;
    use tungstenite::protocol::Role;
    use tungstenite::{Message, WebSocket};

    fn pair(chunk: usize) -> (WebSocket<UnixStream>, Wire<UnixStream>) {
        let (client, server) = UnixStream::pair().unwrap();
        for end in [&client, &server] {
            end.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            end.set_write_timeout(Some(Duration::from_secs(10)))
                .unwrap();
        }
        let limits = Limits {
            decoded: Some(1 << 20),
            threshold: 1 << 20,
            chunk: NonZeroUsize::new(chunk).unwrap(),
        };
        (
            WebSocket::from_raw_socket(client, Role::Client, None),
            Wire::new(
                WebSocket::from_raw_socket(server, Role::Server, None),
                limits,
                Vec::new(),
            ),
        )
    }

    fn send_client(peer: &mut WebSocket<UnixStream>, kind: &str, id: u64, payload: &[u8]) {
        let frame = ClientFrame {
            kind: kind.into(),
            id,
            seq: 0,
            last: None,
            payload: payload.to_vec(),
        };
        peer.send(Message::binary(frame.encode().unwrap())).unwrap();
    }

    fn read_whole(peer: &mut WebSocket<UnixStream>) -> (String, u64, Vec<u8>) {
        let mut expected_seq = 0u64;
        let mut out = Vec::new();
        let mut kind = String::new();
        let mut id = 0u64;
        loop {
            let Message::Binary(raw) = peer.read().unwrap() else {
                panic!("expected binary frame");
            };
            let frame = ClientFrame::decode(&raw).unwrap();
            if expected_seq == 0 {
                kind = frame.kind.clone();
                id = frame.id;
            } else {
                assert_eq!(frame.kind, kind);
                assert_eq!(frame.id, id);
            }
            assert_eq!(frame.seq, expected_seq);
            out.extend_from_slice(&frame.payload);
            if frame.last == Some(true) {
                return (kind, id, out);
            }
            assert_eq!(frame.last, Some(false));
            expected_seq += 1;
        }
    }

    #[test]
    fn a_live_push_sharing_a_discarded_generations_wake_is_not_lost() {
        let mut route = DoorRoute::new().unwrap();
        route.active_subs.insert(7, 2);
        let sink = route.sink();
        // The pump consumed the wake byte, then discarded a late push from a closed generation.
        sink.push_sub(7, 1, vec![], true, false).unwrap();
        route.wake.read_exact(&mut [0]).unwrap();
        route.drain_ready();
        assert!(route.queue.is_empty());

        // Two producers send before the pump sleeps. Both find the wake already armed.
        thread::scope(|scope| {
            for generation in [1, 2] {
                let sink = sink.clone();
                scope.spawn(move || sink.push_sub(7, generation, vec![], true, false).unwrap());
            }
        });
        // An independently readable socket keeps a broken poll from hanging the test.
        let (mut peer, wire) = pair(8);
        send_client(&mut peer, "sub.close", 7, &[]);
        route.wait(wire.tx.socket.get_ref().as_raw_fd()).unwrap();
        assert!(matches!(
            route.pop_outbound(),
            Some(Outbound::SubData { generation: 2, .. })
        ));
        assert!(route.queue.is_empty());
    }

    #[test]
    fn separate_id_spaces_causal_order_chunking_and_generation_isolation() {
        let (mut client, mut wire) = pair(8);
        struct TestHandler {
            sub: Option<(u64, u64, Sink)>,
            closed_count: usize,
        }
        impl DoorHandler for TestHandler {
            fn on_rpc(&mut self, payload: Vec<u8>, complete: Complete<Answer>) -> io::Result<()> {
                // Push updated sub.data BEFORE completing RPC on the same numeric id.
                if let Some((id, generation, sink)) = &self.sub {
                    sink.push_sub(
                        *id,
                        *generation,
                        b"sub-after-write-payload".to_vec(),
                        true,
                        false,
                    )?;
                }
                complete(payload.into())
            }
            fn on_sub_open(
                &mut self,
                id: u64,
                generation: u64,
                payload: Vec<u8>,
                sink: Sink,
            ) -> io::Result<()> {
                sink.push_sub(id, generation, payload, true, false)?;
                self.sub = Some((id, generation, sink));
                Ok(())
            }
            fn on_sub_close(&mut self, _id: u64, _gen: u64) -> io::Result<()> {
                if let Some((id, generation, sink)) = self.sub.take() {
                    // Late push for the closed generation must never leave the wire.
                    let _ =
                        sink.push_sub(id, generation, b"stale-after-close".to_vec(), true, false);
                }
                Ok(())
            }
            fn on_close(&mut self) {
                self.closed_count += 1;
            }
        }

        let server = thread::spawn(move || {
            let mut handler = TestHandler {
                sub: None,
                closed_count: 0,
            };
            wire.pump_door(&mut handler).unwrap();
            assert_eq!(handler.closed_count, 1);
        });

        // Open sub id=7 with a multi-chunk payload.
        send_client(&mut client, "sub.open", 7, b"initial-snapshot-0123456789");
        assert_eq!(
            read_whole(&mut client),
            (
                "sub.data".into(),
                7,
                b"initial-snapshot-0123456789".to_vec()
            )
        );

        // Send RPC with the EXACT SAME numeric id=7: separate namespaces allow it, and
        // sub.data MUST arrive BEFORE rpc.response!
        send_client(&mut client, "rpc.request", 7, b"rpc-reply-7");
        assert_eq!(
            read_whole(&mut client),
            ("sub.data".into(), 7, b"sub-after-write-payload".to_vec())
        );
        assert_eq!(
            read_whole(&mut client),
            ("rpc.response".into(), 7, b"rpc-reply-7".to_vec())
        );

        // Close sub 7 and immediately reuse id=7: stale push from generation 1 is dropped.
        send_client(&mut client, "sub.close", 7, b"");
        send_client(&mut client, "sub.open", 7, b"reopened-generation-2");
        assert_eq!(
            read_whole(&mut client),
            ("sub.data".into(), 7, b"reopened-generation-2".to_vec())
        );

        client.close(None).unwrap();
        let _ = client.read();
        server.join().unwrap();
    }

    proptest! {
        #[test]
        fn coalescing_skips_older_sub_updates_while_preserving_causal_order_before_rpc(
            sub_id in 1u64..8,
            rpc_id in 1u64..8,
            v1 in prop::collection::vec(any::<u8>(), 1..32),
            v2 in prop::collection::vec(any::<u8>(), 1..32),
            rpc_body in prop::collection::vec(any::<u8>(), 1..32),
        ) {
            let mut route = DoorRoute::new().unwrap();
            route.active_subs.insert(sub_id, 1);
            route.pending_rpc.insert(rpc_id);
            let sink = route.sink();
            // Enqueue: SubData(v1), then RpcResponse, then newer SubData(v2) before drain.
            sink.push_sub(sub_id, 1, v1, true, false).unwrap();
            route.back.send(Outbound::RpcResponse {
                id: rpc_id,
                answer: Some(Answer::from(rpc_body.clone())),
            }).unwrap();
            sink.push_sub(sub_id, 1, v2.clone(), true, false).unwrap();

            route.drain_ready();
            // Exactly two items remain: SubData(v2) FIRST (causal order preserved!), RpcResponse SECOND.
            prop_assert_eq!(route.queue.len(), 2);
            match route.queue.pop_front().unwrap() {
                Outbound::SubData { id, generation, bytes, .. } => {
                    prop_assert_eq!(id, sub_id);
                    prop_assert_eq!(generation, 1);
                    prop_assert_eq!(bytes, v2);
                }
                _ => prop_assert!(false, "expected coalesced SubData before RpcResponse"),
            }
            match route.queue.pop_front().unwrap() {
                Outbound::RpcResponse { id, answer } => {
                    prop_assert_eq!(id, rpc_id);
                    prop_assert_eq!(answer.unwrap().into_parts().0, rpc_body);
                }
                _ => prop_assert!(false, "expected RpcResponse second"),
            }
        }
    }
}
