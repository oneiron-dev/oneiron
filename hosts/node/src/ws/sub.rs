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
use host_door_client::connection::DOOR_BATCH_LIMIT;
use host_door_client::ws::MAX_SUB_CLOSE_BATCH_IDS;
use host_door_client::ws::batch::{MAX_WS_BATCH_BYTES, MAX_WS_BATCH_ITEMS};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak, mpsc};
use tungstenite::Error;
use tungstenite::protocol::CloseFrame;
use tungstenite::protocol::frame::coding::CloseCode;

/// Maximum payload bytes accepted in a single `sub.close_batch` envelope.
const MAX_SUB_CLOSE_BATCH_BYTES: usize = 64 * 1024;

/// One coalesced subscription update carried inside a [`Sink::push_sub_batch`] write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubBatchEntry {
    pub id: u64,
    pub generation: u64,
    pub bytes: Vec<u8>,
    pub keep_open: bool,
}

/// Transactional subscription ID reservation guard handed to batch open callbacks.
///
/// Any IDs reserved through [`SubRegistrar::try_reserve`] are rolled back automatically on drop
/// unless [`SubRegistrar::commit`] is called after the batch is accepted for dispatch.
pub struct SubRegistrar<'a> {
    active_subs: &'a mut HashMap<u64, u64>,
    next_generation: &'a mut u64,
    reserved: Vec<u64>,
    committed: bool,
}

impl SubRegistrar<'_> {
    /// Reserves `id` if it is not already open on this connection, returning its monotonic
    /// generation token. Returns `None` if `id` is already open (or duplicated in this batch).
    pub fn try_reserve(&mut self, id: u64) -> Option<u64> {
        if self.active_subs.contains_key(&id) {
            return None;
        }
        let generation = *self.next_generation;
        *self.next_generation = self.next_generation.wrapping_add(1);
        if *self.next_generation == 0 {
            *self.next_generation = 1;
        }
        self.active_subs.insert(id, generation);
        self.reserved.push(id);
        Some(generation)
    }

    /// Releases a single reserved `(id, generation)` immediately (e.g. a door-frame rejection).
    pub fn release(&mut self, id: u64, generation: u64) {
        if self.active_subs.get(&id) == Some(&generation) {
            self.active_subs.remove(&id);
        }
        self.reserved.retain(|&r| r != id);
    }

    /// Commits all remaining reservations so drop leaves them registered.
    pub fn commit(&mut self) {
        self.committed = true;
    }
}

impl Drop for SubRegistrar<'_> {
    fn drop(&mut self) {
        if !self.committed {
            for id in self.reserved.drain(..) {
                self.active_subs.remove(&id);
            }
        }
    }
}

/// Callbacks for one admitted WebSocket connection served by [`Wire::pump_door`].
pub trait DoorHandler {
    fn on_rpc(&mut self, payload: Vec<u8>, complete: Complete<Answer>) -> io::Result<()>;
    fn on_rpc_batch(
        &mut self,
        _payload: Vec<u8>,
        _subs: &mut SubRegistrar<'_>,
        _sink: Sink,
        complete: Complete<Answer>,
    ) -> io::Result<()> {
        let mut bytes = concat!(
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"#,
            r#""message":"rpc.batch is not supported on this connection"}}"#,
        )
        .as_bytes()
        .to_vec();
        bytes.push(b'\n');
        complete(bytes.into())
    }
    fn on_sub_open(
        &mut self,
        id: u64,
        generation: u64,
        payload: Vec<u8>,
        sink: Sink,
    ) -> io::Result<()>;
    fn on_sub_open_batch(
        &mut self,
        _payload: Vec<u8>,
        _subs: &mut SubRegistrar<'_>,
        _sink: Sink,
    ) -> io::Result<()> {
        Ok(())
    }
    fn on_sub_close(&mut self, id: u64, generation: u64) -> io::Result<()>;
    fn on_sub_close_batch(&mut self, closed: Vec<(u64, u64)>) -> io::Result<()> {
        for (id, generation) in closed {
            self.on_sub_close(id, generation)?;
        }
        Ok(())
    }
    fn on_sub_flush(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn on_close(&mut self);
}

/// Handle held by the door loop to push `sub.data` and coalesced `sub.batch` answers onto one
/// connection's single ordered outbound queue (shared with its RPC `Complete` callbacks).
#[derive(Clone)]
pub struct Sink {
    back: Weak<Back>,
}

impl Sink {
    /// Capability belongs to the connection, not to one subscription or generation.
    pub(crate) fn enable_sub_batch(&self) {
        if let Some(back) = self.back.upgrade() {
            back.sub_batch.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn accepts_sub_batch(&self) -> bool {
        self.back
            .upgrade()
            .is_some_and(|back| back.sub_batch.load(Ordering::Relaxed))
    }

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

    /// Enqueues updates together. The pump bounds each batch after superseded entries
    /// have been replaced and stale generations filtered out.
    pub fn push_sub_batch(
        &self,
        items: Vec<SubBatchEntry>,
        end_connection: bool,
    ) -> io::Result<()> {
        let back = self.back.upgrade().ok_or_else(closed)?;
        back.send(Outbound::SubBatch {
            items,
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
    RpcBatchResponse {
        id: u64,
        answer: Option<Answer>,
    },
    SubCloseError {
        id: u64,
        bytes: Vec<u8>,
    },
    SubData {
        id: u64,
        generation: u64,
        bytes: Vec<u8>,
        keep_open: bool,
        end_connection: bool,
    },
    SubBatch {
        items: Vec<SubBatchEntry>,
        end_connection: bool,
    },
}

struct Back {
    out: mpsc::Sender<Outbound>,
    waker: UnixStream,
    sub_batch: AtomicBool,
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
    batch: bool,
    back: Weak<Back>,
}

impl RpcReply {
    fn end(&mut self, answer: Option<Answer>) -> io::Result<()> {
        let back = std::mem::take(&mut self.back)
            .upgrade()
            .ok_or_else(closed)?;
        let item = if self.batch {
            Outbound::RpcBatchResponse {
                id: self.id,
                answer,
            }
        } else {
            Outbound::RpcResponse {
                id: self.id,
                answer,
            }
        };
        back.send(item)
    }
}

impl Drop for RpcReply {
    fn drop(&mut self) {
        if self.back.strong_count() > 0 {
            let _ = self.end(None);
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SubCloseBatchPayload {
    ids: Vec<u64>,
}

struct DoorRoute {
    /// Separate namespace for in-flight `rpc.request` and `rpc.batch` IDs.
    pending_rpc: HashSet<u64>,
    /// Separate namespace for open `sub.open` IDs mapped to their monotonic generation token.
    active_subs: HashMap<u64, u64>,
    next_generation: u64,
    next_sub_batch_id: u64,
    out: mpsc::Receiver<Outbound>,
    queue: VecDeque<Outbound>,
    /// Total items popped from `queue`, enabling O(1) slot lookup in `queued_subs`.
    popped: u64,
    /// Absolute queue slot (`popped + queue_idx`) and position inside that slot (0 for singles).
    /// Replacing a push in place keeps it ahead of any RPC replies already behind it.
    queued_subs: HashMap<(u64, u64), (u64, usize)>,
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
            next_sub_batch_id: 1,
            out: out_rx,
            queue: VecDeque::new(),
            popped: 0,
            queued_subs: HashMap::new(),
            wake,
            back: Arc::new(Back {
                out: out_tx,
                waker,
                woken: AtomicBool::new(false),
                sub_batch: AtomicBool::new(false),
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
            batch: false,
            back: Arc::downgrade(&self.back),
        };
        let complete: Complete<Answer> = Box::new(move |answer: Answer| reply.end(Some(answer)));
        handler.on_rpc(call.payload, complete)
    }

    fn submit_rpc_batch(&mut self, call: Frame, handler: &mut impl DoorHandler) -> io::Result<()> {
        if !self.pending_rpc.insert(call.id) {
            return Err(invalid("RPC already pending"));
        }
        let mut reply = RpcReply {
            id: call.id,
            batch: true,
            back: Arc::downgrade(&self.back),
        };
        let complete: Complete<Answer> = Box::new(move |answer: Answer| reply.end(Some(answer)));
        let sink = self.sink();
        sink.enable_sub_batch();
        let mut registrar = SubRegistrar {
            active_subs: &mut self.active_subs,
            next_generation: &mut self.next_generation,
            reserved: Vec::new(),
            committed: false,
        };
        handler.on_rpc_batch(call.payload, &mut registrar, sink, complete)
    }

    fn submit_sub_open(&mut self, frame: Frame, handler: &mut impl DoorHandler) -> io::Result<()> {
        if self.active_subs.contains_key(&frame.id) {
            return Err(invalid("subscription already open"));
        }
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1);
        if self.next_generation == 0 {
            self.next_generation = 1;
        }
        self.active_subs.insert(frame.id, generation);
        handler.on_sub_open(frame.id, generation, frame.payload, self.sink())
    }

    fn submit_sub_open_batch(
        &mut self,
        frame: Frame,
        handler: &mut impl DoorHandler,
    ) -> io::Result<()> {
        let sink = self.sink();
        sink.enable_sub_batch();
        let mut registrar = SubRegistrar {
            active_subs: &mut self.active_subs,
            next_generation: &mut self.next_generation,
            reserved: Vec::new(),
            committed: false,
        };
        handler.on_sub_open_batch(frame.payload, &mut registrar, sink)
    }

    fn strip_sub_from_queue(&mut self, sub_id: u64, generation: u64) {
        // Free the payload without shifting any slots. The pump skips inactive generations.
        if let Some((abs, pos)) = self.queued_subs.remove(&(sub_id, generation)) {
            match &mut self.queue[(abs - self.popped) as usize] {
                Outbound::SubData { bytes, .. } => *bytes = Vec::new(),
                Outbound::SubBatch { items, .. } => items[pos].bytes = Vec::new(),
                _ => unreachable!("only subscription pushes are indexed"),
            }
        }
    }

    fn submit_sub_close(&mut self, frame: Frame, handler: &mut impl DoorHandler) -> io::Result<()> {
        if let Some(generation) = self.active_subs.remove(&frame.id) {
            self.strip_sub_from_queue(frame.id, generation);
            handler.on_sub_close(frame.id, generation)?;
        }
        Ok(())
    }

    fn refuse_close_batch(&self, id: u64, message: &str) -> io::Result<()> {
        // As for rpc.response, the envelope carries the caller's ID and the inner line
        // uses ID 1. A close never owns a slot in pending_rpc, even if its ID overlaps.
        let error = serde_json::json!({"jsonrpc":"2.0", "id":1, "error":{
            "code":-32600, "message":message, "data":{"word":DOOR_BATCH_LIMIT,
                "max_items":MAX_SUB_CLOSE_BATCH_IDS, "max_bytes":MAX_SUB_CLOSE_BATCH_BYTES}
        }});
        let mut bytes = serde_json::to_vec(&error)?;
        bytes.push(b'\n');
        self.back.send(Outbound::SubCloseError { id, bytes })
    }

    fn submit_sub_close_batch(
        &mut self,
        frame: Frame,
        handler: &mut impl DoorHandler,
    ) -> io::Result<()> {
        if frame.payload.len() > MAX_SUB_CLOSE_BATCH_BYTES {
            return self.refuse_close_batch(frame.id, "sub.close_batch exceeds maximum byte limit");
        }
        let parsed: SubCloseBatchPayload = serde_json::from_slice(&frame.payload)
            .map_err(|_| invalid("invalid sub.close_batch payload"))?;
        if parsed.ids.len() > MAX_SUB_CLOSE_BATCH_IDS {
            return self.refuse_close_batch(frame.id, "sub.close_batch exceeds maximum id count");
        }
        self.back.sub_batch.store(true, Ordering::Relaxed);
        let mut closed = Vec::new();
        for id in parsed.ids {
            if let Some(generation) = self.active_subs.remove(&id) {
                self.strip_sub_from_queue(id, generation);
                closed.push((id, generation));
            }
        }
        if !closed.is_empty() {
            handler.on_sub_close_batch(closed)?;
        }
        Ok(())
    }

    fn submit_sub_flush(&mut self, handler: &mut impl DoorHandler) -> io::Result<()> {
        handler.on_sub_flush()
    }

    fn pop_outbound(&mut self) -> Option<Outbound> {
        let item = self.queue.pop_front()?;
        self.popped += 1;
        match &item {
            Outbound::SubData { id, generation, .. } => {
                self.queued_subs.remove(&(*id, *generation));
            }
            Outbound::SubBatch { items, .. } => {
                for entry in items {
                    self.queued_subs.remove(&(entry.id, entry.generation));
                }
            }
            _ => {}
        }
        Some(item)
    }

    /// Drops stale updates and supersedes queued ones in O(1), including inside a batch. Only
    /// the first pending update for a generation needs a new slot at the back of the FIFO.
    fn queue_update(
        &mut self,
        entry: SubBatchEntry,
        end_connection: bool,
    ) -> Option<SubBatchEntry> {
        let key = (entry.id, entry.generation);
        if self.active_subs.get(&entry.id) != Some(&entry.generation) {
            return None;
        }
        if let Some(&(abs, idx)) = self.queued_subs.get(&key) {
            match &mut self.queue[(abs - self.popped) as usize] {
                Outbound::SubData {
                    bytes,
                    keep_open,
                    end_connection: end,
                    ..
                } => {
                    *bytes = entry.bytes;
                    *keep_open = entry.keep_open;
                    *end |= end_connection;
                }
                Outbound::SubBatch {
                    items,
                    end_connection: end,
                } => {
                    items[idx] = entry;
                    *end |= end_connection;
                }
                _ => unreachable!("only subscription pushes are indexed"),
            }
            return None;
        }
        Some(entry)
    }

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
                    let entry = SubBatchEntry {
                        id,
                        generation,
                        bytes,
                        keep_open,
                    };
                    if let Some(entry) = self.queue_update(entry, end_connection) {
                        let abs = self.popped + self.queue.len() as u64;
                        self.queued_subs.insert((id, generation), (abs, 0));
                        self.queue.push_back(Outbound::SubData {
                            id,
                            generation,
                            bytes: entry.bytes,
                            keep_open,
                            end_connection,
                        });
                    }
                }
                Outbound::SubBatch {
                    items,
                    end_connection,
                } => {
                    let abs = self.popped + self.queue.len() as u64;
                    self.queue.push_back(Outbound::SubBatch {
                        items: Vec::with_capacity(items.len()),
                        end_connection,
                    });
                    let mut count = 0;
                    for entry in items {
                        if let Some(entry) = self.queue_update(entry, end_connection) {
                            self.queued_subs
                                .insert((entry.id, entry.generation), (abs, count));
                            if let Some(Outbound::SubBatch { items, .. }) = self.queue.back_mut() {
                                items.push(entry);
                            }
                            count += 1;
                        }
                    }
                    if count == 0 && !end_connection {
                        self.queue.pop_back();
                    }
                }
                reply @ (Outbound::RpcResponse { .. }
                | Outbound::RpcBatchResponse { .. }
                | Outbound::SubCloseError { .. }) => self.queue.push_back(reply),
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
                let batch = matches!(&item, Outbound::RpcBatchResponse { .. });
                match item {
                    Outbound::RpcResponse { id, answer }
                    | Outbound::RpcBatchResponse { id, answer } => {
                        route.pending_rpc.remove(&id);
                        let Some(answer) = answer else {
                            if wrote {
                                let _ = self.tx.flush();
                            }
                            return Err(io::Error::new(
                                io::ErrorKind::BrokenPipe,
                                "RPC dropped unanswered",
                            ));
                        };
                        let (bytes, last, closed_subs) = answer.into_full_parts();
                        for (sub_id, generation) in closed_subs {
                            if route.active_subs.get(&sub_id) == Some(&generation) {
                                route.active_subs.remove(&sub_id);
                            }
                        }
                        if batch {
                            self.reply_batch_buffered(id, &bytes)?;
                        } else {
                            self.reply_buffered(id, &bytes)?;
                        }
                        wrote = true;
                        if last {
                            self.tx.flush()?;
                            return self.close_policy();
                        }
                    }
                    Outbound::SubCloseError { id, bytes } => {
                        self.reply_buffered(id, &bytes)?;
                        wrote = true;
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
                    Outbound::SubBatch {
                        items: mut live,
                        end_connection,
                    } => {
                        live.retain(|entry| {
                            if route.active_subs.get(&entry.id) != Some(&entry.generation) {
                                return false;
                            }
                            if !entry.keep_open {
                                route.active_subs.remove(&entry.id);
                            }
                            true
                        });
                        wrote |= !live.is_empty();
                        self.send_live_updates(&mut route, &live)?;
                        if end_connection {
                            self.tx.flush()?;
                            return self.close_policy();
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
                DoorInput::Frame(DoorFrame::RpcBatch(call)) => {
                    route.submit_rpc_batch(call, guard.handler)?;
                }
                DoorInput::Frame(DoorFrame::SubOpen(frame)) => {
                    route.submit_sub_open(frame, guard.handler)?;
                }
                DoorInput::Frame(DoorFrame::SubOpenBatch(frame)) => {
                    route.submit_sub_open_batch(frame, guard.handler)?;
                }
                DoorInput::Frame(DoorFrame::SubClose(frame)) => {
                    route.submit_sub_close(frame, guard.handler)?;
                }
                DoorInput::Frame(DoorFrame::SubCloseBatch(frame)) => {
                    route.submit_sub_close_batch(frame, guard.handler)?;
                }
                DoorInput::Frame(DoorFrame::SubFlush) => {
                    route.submit_sub_flush(guard.handler)?;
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

    fn send_live_updates(
        &mut self,
        route: &mut DoorRoute,
        mut live: &[SubBatchEntry],
    ) -> io::Result<()> {
        let batch = route.back.sub_batch.load(Ordering::Relaxed);
        while let Some(first) = live.first() {
            let count = if batch { batch_prefix(live) } else { 0 };
            if count < 2 {
                // A single large answer still travels as ordinary chunked sub.data.
                self.send_sub_data_buffered(first.id, &first.bytes)?;
                live = &live[1..];
            } else {
                let id = route.next_sub_batch_id;
                route.next_sub_batch_id = id.wrapping_add(1).max(1);
                let (items, rest) = live.split_at(count);
                self.send_sub_batch_buffered(id, &encode_sub_batch_payload(items))?;
                live = rest;
            }
        }
        Ok(())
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

/// Size after queue coalescing: a replacement may be larger than the original item.
/// Reserve 32 bytes for the JSON wrapper and 40 per item for punctuation and a u64 ID.
fn batch_prefix(items: &[SubBatchEntry]) -> usize {
    let mut remaining = MAX_WS_BATCH_BYTES - 32;
    let mut count = 0;
    for item in items.iter().take(MAX_WS_BATCH_ITEMS) {
        let Some(left) = remaining.checked_sub(item.bytes.len() + 40) else {
            break;
        };
        remaining = left;
        count += 1;
    }
    count
}

/// Stitches pre-rendered JSON-RPC subscription payloads into ONE `sub.batch` JSON line without
/// re-parsing or copying through an intermediate `serde_json::Value` tree.
fn encode_sub_batch_payload(items: &[SubBatchEntry]) -> Vec<u8> {
    let mut cap = 32usize;
    for item in items {
        cap = cap.saturating_add(item.bytes.len() + 40);
    }
    let mut out = Vec::with_capacity(cap);
    out.extend_from_slice(br#"{"jsonrpc":"2.0","items":["#);
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push(b',');
        }
        out.extend_from_slice(format!(r#"{{"id":{},"data":"#, item.id).as_bytes());
        out.extend_from_slice(item.bytes.trim_ascii_end());
        out.push(b'}');
    }
    out.extend_from_slice(b"]}\n");
    out
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    use crate::ws::tests::{Peer, pair, read_whole, send};
    use proptest::prelude::*;
    use std::thread;
    use tungstenite::error::ProtocolError;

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
        let (mut peer, wire) = pair(1 << 20, 8, &[]);
        send(&mut peer, "sub.close", 7, &[]);
        route.wait(wire.tx.socket.get_ref().as_raw_fd()).unwrap();
        assert!(matches!(
            route.pop_outbound(),
            Some(Outbound::SubData { generation: 2, .. })
        ));
        assert!(route.queue.is_empty());
    }

    #[derive(Default)]
    struct Service {
        active: Vec<(u64, u64, Sink)>,
        held: Option<Complete<Answer>>,
        closed: usize,
    }

    fn batch(subs: &[(u64, u64, Sink)]) -> io::Result<()> {
        let items = subs
            .iter()
            .map(|(id, generation, _)| SubBatchEntry {
                id: *id,
                generation: *generation,
                bytes: format!(r#"{{"v":{id}}}"#).into_bytes(),
                keep_open: true,
            })
            .collect();
        subs[0].2.push_sub_batch(items, false)
    }

    impl DoorHandler for Service {
        fn on_sub_open(
            &mut self,
            id: u64,
            generation: u64,
            payload: Vec<u8>,
            sink: Sink,
        ) -> io::Result<()> {
            if !payload.is_empty() {
                sink.push_sub(id, generation, payload, true, false)?;
            }
            self.active.push((id, generation, sink));
            Ok(())
        }

        fn on_sub_close(&mut self, id: u64, generation: u64) -> io::Result<()> {
            let index = self
                .active
                .iter()
                .position(|(i, g, _)| (*i, *g) == (id, generation))
                .unwrap();
            let (_, _, sink) = self.active.remove(index);
            // A push already in flight may arrive after the close or even a reopen.
            sink.push_sub(id, generation, b"stale".to_vec(), true, false)
        }

        fn on_close(&mut self) {
            self.closed += 1;
        }

        fn on_rpc(&mut self, payload: Vec<u8>, complete: Complete<Answer>) -> io::Result<()> {
            if payload == b"hold" {
                assert!(self.held.replace(complete).is_none());
                return Ok(());
            }
            if let [(id, generation, sink)] = self.active.as_slice() {
                sink.push_sub(*id, *generation, UPDATE.to_vec(), true, false)?;
            } else {
                batch(&self.active)?;
            }
            if payload == b"drop" {
                self.held.take().unwrap()(ANSWER.to_vec().into())?;
                drop(complete);
                return Ok(());
            }
            complete(payload.into())
        }

        fn on_rpc_batch(
            &mut self,
            payload: Vec<u8>,
            subs: &mut SubRegistrar<'_>,
            sink: Sink,
            complete: Complete<Answer>,
        ) -> io::Result<()> {
            if payload != b"subscribe" {
                return self.on_rpc(payload, complete);
            }
            let both = [10, 11].map(|id| (id, subs.try_reserve(id).unwrap(), sink.clone()));
            subs.commit();
            batch(&both)?;
            let [kept, (id, generation, _)] = both;
            self.active.push(kept);
            complete(Answer::with_closed_subs(
                payload,
                false,
                vec![(id, generation)],
            ))
        }
    }

    const UPDATE: &[u8] = b"sub-data-before-drop-0123456789";
    const ANSWER: &[u8] = b"rpc-answer-before-drop";

    fn serving(chunk: usize) -> (Peer, thread::JoinHandle<io::Result<()>>) {
        let (client, mut wire) = pair(1 << 20, chunk, &[]);
        let server = thread::spawn(move || {
            let mut handler = Service::default();
            let result = wire.pump_door(&mut handler);
            assert_eq!(handler.closed, 1);
            result
        });
        (client, server)
    }

    fn expect(client: &mut Peer, kind: &str, id: u64, bytes: &[u8]) {
        let frame = read_whole(client);
        assert_eq!((frame.kind.as_str(), frame.id), (kind, id));
        assert_eq!(frame.payload, bytes);
    }

    fn expect_batch(client: &mut Peer, ids: [u64; 2]) {
        let frame = read_whole(client);
        assert_eq!((frame.kind.as_str(), frame.id), ("sub.batch", 1));
        let body: serde_json::Value = serde_json::from_slice(&frame.payload).unwrap();
        let expected = ids.map(|id| serde_json::json!({"id":id,"data":{"v":id}}));
        assert_eq!(body["items"], serde_json::json!(expected));
    }

    #[test]
    fn separate_id_spaces_causal_order_chunking_and_generation_isolation() {
        let (mut client, server) = serving(8);
        let snapshot = b"initial-snapshot-0123456789";
        send(&mut client, "sub.open", 7, snapshot);
        expect(&mut client, "sub.data", 7, snapshot);
        send(&mut client, "rpc.request", 7, b"rpc-reply-7");
        expect(&mut client, "sub.data", 7, UPDATE);
        expect(&mut client, "rpc.response", 7, b"rpc-reply-7");
        send(&mut client, "sub.close", 7, b"");
        let reopened = b"reopened-generation-2";
        send(&mut client, "sub.open", 7, reopened);
        expect(&mut client, "sub.data", 7, reopened);
        client.close(None).unwrap();
        server.join().unwrap().unwrap();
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
        #[test]
        fn a_newer_single_push_replaces_its_batch_slot_ahead_of_the_rpc(
            id in any::<u64>(),
            pos in 0usize..2,
            bytes in prop::collection::vec(any::<u8>(), 1..32),
        ) {
            let mut route = DoorRoute::new().unwrap();
            let ids = [id, !id];
            let items = ids.map(|id| {
                route.active_subs.insert(id, 1);
                SubBatchEntry { id, generation: 1, bytes: vec![], keep_open: true }
            });
            let sink = route.sink();
            sink.push_sub_batch(items.into(), false).unwrap();
            route.back.send(Outbound::RpcBatchResponse {
                id,
                answer: Some(Answer::from(vec![])),
            }).unwrap();
            sink.push_sub(ids[pos], 1, bytes.clone(), true, false).unwrap();
            route.drain_ready();
            let Some(Outbound::SubBatch { items, .. }) = route.pop_outbound() else {
                panic!("batch must stay ahead of the RPC");
            };
            prop_assert_eq!(&items[pos].bytes, &bytes);
            prop_assert!(items[1 - pos].bytes.is_empty());
            let next = route.pop_outbound();
            prop_assert!(matches!(next, Some(Outbound::RpcBatchResponse { .. })), "RPC next");
            prop_assert!(route.pop_outbound().is_none());
        }
    }

    #[test]
    fn rpc_batch_and_sub_batch_coalesce_and_release_closed_subs() {
        let (mut client, server) = serving(256);
        send(&mut client, "rpc.batch", 42, b"subscribe");
        expect_batch(&mut client, [10, 11]);
        expect(&mut client, "rpc.batch.response", 42, b"subscribe");
        send(&mut client, "sub.open", 11, b"reopened");
        expect(&mut client, "sub.data", 11, b"reopened");
        send(&mut client, "sub.close_batch", 1, br#"{"ids":[10,11]}"#);
        client.close(None).unwrap();
        server.join().unwrap().unwrap();
    }

    #[test]
    fn buffered_frames_flush_before_dropped_rpc_ends_connection() {
        for (kind, response, ids) in [
            ("rpc.request", "rpc.response", &[10u64][..]),
            ("rpc.batch", "rpc.batch.response", &[20, 21][..]),
        ] {
            let (mut client, server) = serving(16);
            for &id in ids {
                send(&mut client, "sub.open", id, b"");
            }
            send(&mut client, kind, 1, b"hold");
            send(&mut client, kind, 2, b"drop");
            if let [id] = ids {
                expect(&mut client, "sub.data", *id, UPDATE);
            } else {
                expect_batch(&mut client, [20, 21]);
            }
            expect(&mut client, response, 1, ANSWER);
            assert!(matches!(
                client.read(),
                Err(Error::Protocol(ProtocolError::ResetWithoutClosingHandshake))
            ));
            let error = server.join().unwrap().unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        }
    }
}
