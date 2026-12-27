//! Host-owned duplex connection pool and single-reader WebSocket worker for `HttpPort`
//! (`OutsidePort::connect` / `OutsidePort::close_duplex`).
//!
//! `SessionBook` (in `core-gate`) owns scopes, socket generations, lane reservations, cursors,
//! rotation, and retirement. This module owns ONLY the actual TCP/TLS/WebSocket connections keyed
//! by `SessionBook` generation: it never chooses scopes or generations, never falls back to HTTP
//! or retries on its own, verifies exact destination & TLS certificates via `HttpPort::session`,
//! wipes login headers immediately after the 101 upgrade, pumps messages on a single reader
//! without blocking the Gate tick, and fails closed on `Handle` or `Pool` drop.

use super::{
    Bounded, HttpPort, NAME_NOT_RESOLVED, Resolver, a_header_written_for_it, host_header, left,
    no_session, wipe,
};
use crate::outside::websocket::{self, Duplex as WsDuplex, Message as WsMessage, ReadStep};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate::effect::WireRequest;
use core_gate::effect::duplex::{DuplexConnection, DuplexEnd, DuplexEvent};
use core_pack_api::outside::duplex::{self, Message};
use core_pack_api::outside::named::Endpoint;
use core_pack_api::runner::limit_wait;
use rustls::ClientConnection;
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// Max queued inbound events per call handle before closing the socket (backpressure cap).
const MAX_QUEUED_EVENTS: usize = 2048;

/// Exact admitted destination key for a pooled socket generation; a warm reuse must match every
/// field or is rejected before any I/O.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EndpointKey {
    host: String,
    server_name: String,
    port: u16,
    tls: bool,
    path: String,
}

/// Host-owned pool of active and warm idle duplex connections keyed by `SessionBook` generation.
#[derive(Default)]
pub(super) struct Pool {
    state: Mutex<PoolState>,
}

#[derive(Default)]
struct PoolState {
    closed: bool,
    sockets: BTreeMap<u64, Arc<SocketEntry>>,
}

impl Pool {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn lock(&self) -> MutexGuard<'_, PoolState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn has_live_work(&self) -> bool {
        let state = self.lock();
        state
            .sockets
            .values()
            .any(|entry| !entry.inner().calls.is_empty())
    }

    pub(super) fn close(&self, generation: u64) {
        let removed = self.lock().sockets.remove(&generation);
        if let Some(entry) = removed {
            entry.shutdown();
        }
    }

    fn remove_if_same(&self, generation: u64, target: &Arc<SocketEntry>) {
        let mut state = self.lock();
        if state
            .sockets
            .get(&generation)
            .is_some_and(|cur| Arc::ptr_eq(cur, target))
        {
            state.sockets.remove(&generation);
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        let entries: Vec<Arc<SocketEntry>> = {
            let mut state = self.lock();
            state.closed = true;
            std::mem::take(&mut state.sockets).into_values().collect()
        };
        for entry in entries {
            entry.shutdown();
        }
    }
}

/// Starts or reuses a host-owned duplex connection for `generation` to the exact admitted
/// `endpoint`, returning a non-blocking per-call handle immediately.
pub(super) fn connect(
    port: &HttpPort,
    pool: &Arc<Pool>,
    endpoint: &Endpoint,
    generation: u64,
    _sent_under: Id,
    max_message_bytes: usize,
    wire_bytes: &[u8],
) -> Box<dyn DuplexConnection> {
    let permit = super::WorkerPermit::capture();
    if !permit.live() {
        return Box::new(ImmediateEnd::before_create("send authority revoked".into()));
    }
    let parsed = match parse_connect_request(port, endpoint, max_message_bytes, wire_bytes) {
        Ok(req) => req,
        Err(why) => return Box::new(ImmediateEnd::before_create(why)),
    };

    // Fast path: check for an existing pooled socket under `generation`.
    let existing = {
        let state = pool.lock();
        if state.closed {
            return Box::new(ImmediateEnd::before_create(
                "the host duplex pool is shut down".to_string(),
            ));
        }
        state.sockets.get(&generation).cloned()
    };

    if let Some(entry) = existing {
        if entry.endpoint_key != parsed.endpoint_key {
            drop(parsed.broker_header);
            return Box::new(ImmediateEnd::before_create(
                "pooled duplex socket destination does not match the admitted endpoint".to_string(),
            ));
        }
        let mut shared = entry.inner();
        let expired = Instant::now() >= entry.lifetime_until;
        let cancelled = entry.cancelled.load(Ordering::Acquire);
        if matches!(shared.phase, Phase::Dead) && shared.calls.is_empty() && !expired && !cancelled
        {
            // Idle warm socket died before this call attached: remove and fall through to open a
            // fresh authenticated connection (`reused: false`) deterministically.
            drop(shared);
            pool.remove_if_same(generation, &entry);
            entry.shutdown();
        } else if expired || matches!(shared.phase, Phase::Dead) || cancelled {
            drop(shared);
            drop(parsed.broker_header);
            pool.remove_if_same(generation, &entry);
            entry.shutdown();
            return Box::new(ImmediateEnd::before_create(
                "pooled duplex socket closed before send".to_string(),
            ));
        } else {
            // Login header is not needed on an already-upgraded warm socket; wipe immediately.
            drop(parsed.broker_header);
            let capacity = if entry.correlated {
                entry.max_active
            } else {
                1
            };
            if shared.calls.len() >= capacity {
                return Box::new(ImmediateEnd::before_create(
                    "pooled duplex socket is at active lane capacity".to_string(),
                ));
            }
            shared.next_token += 1;
            let token = shared.next_token;
            let mut inbox = VecDeque::new();
            if matches!(shared.phase, Phase::Open) {
                inbox.push_back(DuplexEvent::Open { reused: true });
            }
            shared.calls.insert(
                token,
                CallSlot {
                    inbox,
                    deadline: parsed.call_deadline,
                    sent_any: false,
                    done: false,
                },
            );
            drop(shared);
            entry.watch(&permit);
            entry.wake();
            return Box::new(Handle {
                permit,
                pool: Arc::clone(pool),
                generation,
                entry,
                token,
                finished: false,
            });
        }
    }

    // Fresh socket path: build the verified TLS session BEFORE spawning or connecting.
    let tls_session = if endpoint.tls {
        match port.session(&endpoint.server_name) {
            Ok(session) => Some(session),
            Err(why) => return Box::new(ImmediateEnd::before_create(why)),
        }
    } else {
        None
    };

    let (wake_rx, wake_tx) = match std::io::pipe() {
        Ok(pair) => pair,
        Err(e) => {
            return Box::new(ImmediateEnd::before_create(format!(
                "no wake pipe for duplex worker ({})",
                e.kind()
            )));
        }
    };

    let entry = SocketEntry::new(&parsed, wake_tx);

    {
        let mut state = pool.lock();
        if state.closed {
            return Box::new(ImmediateEnd::before_create(
                "the host duplex pool is shut down".to_string(),
            ));
        }
        if let Some(prev) = state.sockets.insert(generation, Arc::clone(&entry)) {
            prev.shutdown();
        }
    }

    entry.watch(&permit);
    let upgrade = permit.clone();
    let worker_pool = Arc::clone(pool);
    let worker_entry = Arc::clone(&entry);
    let resolver = port.network.resolver.clone();
    let authority = parsed.authority;
    let path = parsed.endpoint_key.path;
    let server_name = parsed.endpoint_key.server_name;
    let port_num = parsed.endpoint_key.port;
    let limit = parsed.limit;
    let call_deadline = parsed.call_deadline;
    let broker_header = parsed.broker_header;

    let spawned = std::thread::Builder::new()
        .name("duplex-socket".to_string())
        .spawn(move || {
            upgrade.run(|| {
                run_worker(
                    worker_pool,
                    generation,
                    worker_entry,
                    wake_rx,
                    resolver,
                    server_name,
                    port_num,
                    authority,
                    path,
                    tls_session,
                    broker_header,
                    limit,
                    call_deadline,
                )
            });
        });

    if let Err(e) = spawned {
        pool.remove_if_same(generation, &entry);
        entry.shutdown();
        return Box::new(ImmediateEnd::before_create(format!(
            "no duplex worker thread could be started ({})",
            e.kind()
        )));
    }

    Box::new(Handle {
        pool: Arc::clone(pool),
        permit,
        generation,
        entry,
        token: 1,
        finished: false,
    })
}

struct ParsedConnect {
    endpoint_key: EndpointKey,
    authority: String,
    broker_header: Option<(String, Zeroizing<Vec<u8>>)>,
    limit: usize,
    call_deadline: Instant,
    lifetime_until: Instant,
    correlated: bool,
    max_active: usize,
}

fn parse_connect_request(
    port: &HttpPort,
    endpoint: &Endpoint,
    max_message_bytes: usize,
    wire_bytes: &[u8],
) -> Result<ParsedConnect, String> {
    let mut wire = WireRequest::read(wire_bytes).ok_or("the port was handed no wire request")?;
    let check_res = (|| -> Result<ParsedConnect, String> {
        if let Some(why) = another_reach(endpoint, &wire) {
            return Err(why.to_string());
        }
        if !wire.query.is_empty() {
            return Err("a duplex upgrade carries no query string".to_string());
        }
        if let Some(name) = a_header_written_for_it(&wire) {
            return Err(format!(
                "the request's own headers name {name:?}, a header this host or the broker writes"
            ));
        }
        if let Some((name, _)) = wire.headers.iter().find(|(n, _)| {
            n.eq_ignore_ascii_case("upgrade")
                || n.to_ascii_lowercase().starts_with("sec-websocket-")
        }) {
            return Err(format!(
                "the request's own headers name {name:?}, a reserved WebSocket header"
            ));
        }
        let broker_header = wire
            .header
            .take()
            .map(|(name, value)| (name, Zeroizing::new(value)));
        let terms = endpoint
            .socket
            .ok_or("the named endpoint offers no socket terms")?;
        if max_message_bytes == 0 {
            return Err("duplex message limit must be positive".to_string());
        }
        let limit = max_message_bytes.min(port.network.largest_answer).max(1);
        let timeout = wire
            .within_ms
            .map_or(port.network.deadline, Duration::from_millis);
        let now = Instant::now();
        let call_deadline = now + limit_wait(timeout);
        let lifetime_until = now + limit_wait(Duration::from_millis(u64::from(terms.lifetime_ms)));
        let authority = host_header(endpoint);
        Ok(ParsedConnect {
            endpoint_key: EndpointKey {
                host: endpoint.host.clone(),
                server_name: endpoint.server_name.clone(),
                port: endpoint.port,
                tls: endpoint.tls,
                path: wire.path.clone(),
            },
            authority,
            broker_header,
            limit,
            call_deadline,
            lifetime_until,
            correlated: terms.stream_lanes,
            max_active: usize::try_from(terms.max_active).unwrap_or(1).max(1),
        })
    })();
    wipe(&mut wire);
    check_res
}

fn another_reach(endpoint: &Endpoint, wire: &WireRequest) -> Option<&'static str> {
    let expected_host = if endpoint.server_name.contains(':') {
        format!("[{}]:{}", endpoint.server_name, endpoint.port)
    } else {
        format!("{}:{}", endpoint.server_name, endpoint.port)
    };
    let loopback = endpoint
        .server_name
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback());
    let under_base = wire
        .path
        .strip_prefix(endpoint.base.as_str())
        .is_some_and(|suffix| endpoint.path(suffix).is_ok());

    if endpoint.host != expected_host {
        Some("the endpoint's host is not its server name at its port")
    } else if !endpoint.tls && !loopback {
        Some("an endpoint in the clear reaches a literal loopback address alone, never a name")
    } else if wire.destination != endpoint.host {
        Some("the request is for another host than its endpoint's")
    } else if !under_base {
        Some("the request's path is not its endpoint's base and a plain suffix")
    } else {
        None
    }
}

/// Handle returned immediately when pre-connect checks fail before spawning a worker.
struct ImmediateEnd {
    event: Option<DuplexEvent>,
}

impl ImmediateEnd {
    fn before_create(why: String) -> Self {
        Self {
            event: Some(DuplexEvent::End(DuplexEnd::BeforeCreate { why })),
        }
    }
}

impl DuplexConnection for ImmediateEnd {
    fn poll(&mut self) -> Vec<DuplexEvent> {
        self.event.take().into_iter().collect()
    }
    fn send(&mut self, _message: Message) -> Result<(), Refusal> {
        Err(Refusal::new(
            duplex::words::UNAVAILABLE,
            "the duplex connection never opened",
        ))
    }
    fn finish(&mut self) {
        self.event = None;
    }
    fn abort(&mut self) {
        self.event = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Connecting,
    Open,
    Dead,
}

struct CallSlot {
    inbox: VecDeque<DuplexEvent>,
    deadline: Instant,
    sent_any: bool,
    done: bool,
}

struct OutboundMsg {
    permit: super::WorkerPermit,
    token: u64,
    message: Message,
    committed: bool,
}

struct Shared {
    phase: Phase,
    next_token: u64,
    calls: BTreeMap<u64, CallSlot>,
    outbound: VecDeque<OutboundMsg>,
}

struct SocketEntry {
    endpoint_key: EndpointKey,
    max_message_bytes: usize,
    lifetime_until: Instant,
    correlated: bool,
    max_active: usize,
    cancelled: Arc<AtomicBool>,
    wake_pending: AtomicBool,
    wake_tx: Mutex<Option<PipeWriter>>,
    tcp_shutdown: Mutex<Option<TcpStream>>,
    shared: Mutex<Shared>,
}

impl SocketEntry {
    fn new(parsed: &ParsedConnect, wake_tx: PipeWriter) -> Arc<Self> {
        Arc::new(Self {
            endpoint_key: parsed.endpoint_key.clone(),
            max_message_bytes: parsed.limit,
            lifetime_until: parsed.lifetime_until,
            correlated: parsed.correlated,
            max_active: parsed.max_active,
            cancelled: Arc::new(AtomicBool::new(false)),
            wake_pending: AtomicBool::new(false),
            wake_tx: Mutex::new(Some(wake_tx)),
            tcp_shutdown: Mutex::new(None),
            shared: Mutex::new(Shared {
                phase: Phase::Connecting,
                next_token: 1,
                calls: BTreeMap::from([(
                    1,
                    CallSlot {
                        inbox: VecDeque::new(),
                        deadline: parsed.call_deadline,
                        sent_any: false,
                        done: false,
                    },
                )]),
                outbound: VecDeque::new(),
            }),
        })
    }

    fn watch(self: &Arc<Self>, permit: &super::WorkerPermit) {
        let socket = Arc::downgrade(self);
        permit.stop.register(move || {
            if let Some(entry) = socket.upgrade() {
                entry.shutdown();
                entry.finish_all_cut("send authority revoked");
            }
        });
    }

    fn inner(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self) {
        if !self.wake_pending.swap(true, Ordering::SeqCst) {
            let mut guard = self.wake_tx.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(writer) = guard.as_mut() {
                let _ = writer.write(&[1u8]);
            }
        }
    }

    fn hold_tcp(&self, stream: &TcpStream) -> bool {
        if self.cancelled.load(Ordering::Acquire) {
            return false;
        }
        if let Ok(cloned) = stream.try_clone() {
            *self
                .tcp_shutdown
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(cloned);
        }
        if self.cancelled.load(Ordering::Acquire) {
            self.shutdown_tcp();
            return false;
        }
        true
    }

    fn shutdown_tcp(&self) {
        if let Some(stream) = self
            .tcp_shutdown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn shutdown(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.shutdown_tcp();
        if let Some(mut writer) = self
            .wake_tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = writer.write(&[1u8]);
        }
    }

    fn finish_all_before_create(&self, why: &str) {
        let mut shared = self.inner();
        shared.phase = Phase::Dead;
        shared.outbound.clear();
        for slot in shared.calls.values_mut() {
            if !slot.done {
                slot.done = true;
                slot.inbox.push_back(DuplexEvent::End(
                    if self.cancelled.load(Ordering::Acquire) {
                        DuplexEnd::Cancelled
                    } else {
                        DuplexEnd::BeforeCreate {
                            why: why.to_string(),
                        }
                    },
                ));
            }
        }
    }

    fn finish_all_closed(&self) {
        let mut shared = self.inner();
        shared.phase = Phase::Dead;
        shared.outbound.clear();
        for slot in shared.calls.values_mut() {
            if !slot.done {
                slot.done = true;
                slot.inbox.push_back(DuplexEvent::End(DuplexEnd::Closed));
            }
        }
    }

    fn finish_all_cut(&self, why: &str) {
        let mut shared = self.inner();
        let was_connecting = matches!(shared.phase, Phase::Connecting);
        shared.phase = Phase::Dead;
        shared.outbound.clear();
        let cancelled = self.cancelled.load(Ordering::Acquire);
        for slot in shared.calls.values_mut() {
            if !slot.done {
                slot.done = true;
                let end = if cancelled {
                    DuplexEnd::Cancelled
                } else if was_connecting || !slot.sent_any {
                    DuplexEnd::BeforeCreate {
                        why: why.to_string(),
                    }
                } else {
                    DuplexEnd::CutAfterSend {
                        why: why.to_string(),
                    }
                };
                slot.inbox.push_back(DuplexEvent::End(end));
            }
        }
    }

    fn should_send_outbound(&self, token: u64, committed: bool) -> bool {
        if committed {
            return true;
        }
        let mut shared = self.inner();
        let Some(slot) = shared.calls.get_mut(&token).filter(|s| !s.done) else {
            return false;
        };
        if self.correlated && Instant::now() >= slot.deadline {
            slot.done = true;
            slot.inbox.push_back(DuplexEvent::End(DuplexEnd::Cancelled));
            return false;
        }
        slot.sent_any = true;
        true
    }

    fn deliver_inbound(&self, msg: Message) -> Result<(), &'static str> {
        let mut shared = self.inner();
        if shared.calls.values().all(|s| s.done) {
            // Unexpected unsolicited message on an idle warm socket: close immediately so
            // stale frames can never bleed into a subsequent call.
            return Err("unsolicited message on idle duplex socket");
        }
        let now = Instant::now();
        for slot in shared.calls.values_mut().filter(|s| !s.done) {
            if self.correlated && now >= slot.deadline {
                slot.done = true;
                slot.inbox.push_back(DuplexEvent::End(DuplexEnd::Cancelled));
                continue;
            }
            if slot.inbox.len() >= MAX_QUEUED_EVENTS {
                return Err("duplex inbound queue exceeded ceiling");
            }
            slot.inbox.push_back(DuplexEvent::Message(msg.clone()));
        }
        Ok(())
    }
}

struct Handle {
    permit: super::WorkerPermit,
    pool: Arc<Pool>,
    generation: u64,
    entry: Arc<SocketEntry>,
    token: u64,
    finished: bool,
}

impl DuplexConnection for Handle {
    fn poll(&mut self) -> Vec<DuplexEvent> {
        let mut shared = self.entry.inner();
        let Some(slot) = shared.calls.get_mut(&self.token) else {
            return Vec::new();
        };
        slot.inbox.drain(..).collect()
    }

    fn send(&mut self, message: Message) -> Result<(), Refusal> {
        if self.finished || !self.permit.live() || self.entry.cancelled.load(Ordering::Acquire) {
            return Err(Refusal::new(
                duplex::words::CANCELLED,
                "the duplex handle is closed or cancelled",
            ));
        }
        if message.len() > self.entry.max_message_bytes {
            return Err(Refusal::new(
                duplex::words::STEP,
                "duplex outbound message exceeds the admitted size ceiling",
            ));
        }
        let mut shared = self.entry.inner();
        let slot_sent_any = shared.calls.get(&self.token).is_some_and(|s| s.sent_any);
        if matches!(shared.phase, Phase::Dead) {
            let word = if slot_sent_any {
                duplex::words::CUT_AFTER_SEND
            } else {
                duplex::words::UNAVAILABLE
            };
            return Err(Refusal::new(word, "the duplex connection is dead"));
        }
        let Some(slot) = shared.calls.get_mut(&self.token) else {
            return Err(Refusal::new(
                duplex::words::CANCELLED,
                "the duplex call is no longer attached",
            ));
        };
        if slot.done {
            return Err(Refusal::new(
                duplex::words::CANCELLED,
                "the duplex call already ended",
            ));
        }
        slot.sent_any = true;
        shared.outbound.push_back(OutboundMsg {
            permit: self.permit.clone(),
            token: self.token,
            message,
            committed: false,
        });
        drop(shared);
        self.entry.wake();
        Ok(())
    }

    fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        let mut shared = self.entry.inner();
        shared.calls.remove(&self.token);
        for item in &mut shared.outbound {
            if item.token == self.token {
                item.committed = true;
            }
        }
        drop(shared);
        self.entry.wake();
    }

    fn abort(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        let close_socket = {
            let mut shared = self.entry.inner();
            shared.calls.remove(&self.token);
            shared.outbound.retain(|item| item.token != self.token);
            !self.entry.correlated || shared.calls.is_empty()
        };
        if close_socket {
            self.pool.remove_if_same(self.generation, &self.entry);
            self.entry.shutdown();
        } else {
            self.entry.wake();
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.finished {
            self.abort();
        }
    }
}

/// Ensures the worker always removes itself from the pool and terminates any waiting calls on exit.
struct WorkerGuard {
    pool: Arc<Pool>,
    generation: u64,
    entry: Arc<SocketEntry>,
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        self.pool.remove_if_same(self.generation, &self.entry);
        self.entry.shutdown_tcp();
        self.entry.finish_all_cut("duplex worker stopped");
    }
}

/// Plain loopback TCP or verified TLS stream implementing deadline-bounded `Read + Write` for
/// `websocket::Duplex`.
struct TransportStream {
    socket: Bounded,
    conn: Option<ClientConnection>,
}

enum TlsReady {
    Plaintext,
    NeedMore,
    Eof,
}

impl TransportStream {
    fn set_deadline(&mut self, until: Instant) {
        self.socket.until = until;
    }

    fn tcp(&self) -> &TcpStream {
        &self.socket.socket
    }

    fn has_plaintext(&mut self) -> bool {
        self.conn.as_mut().is_some_and(|conn| {
            conn.process_new_packets()
                .is_ok_and(|io| io.plaintext_bytes_to_read() > 0)
        })
    }

    /// Reads one TLS record when `socket` is poll-ready so TLS 1.3 post-handshake messages
    /// (such as `NewSessionTicket`) are consumed without blocking `websocket::Duplex::read_step`
    /// when an outbound write is waiting.
    fn pump_tls_ready(&mut self) -> io::Result<TlsReady> {
        let socket = &mut self.socket;
        let Some(conn) = &mut self.conn else {
            return Ok(TlsReady::Plaintext);
        };
        let state = conn
            .process_new_packets()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if state.plaintext_bytes_to_read() > 0 {
            return Ok(TlsReady::Plaintext);
        }
        if state.peer_has_closed() {
            return Ok(TlsReady::Eof);
        }
        let n = conn.read_tls(socket)?;
        if n == 0 {
            return Ok(TlsReady::Eof);
        }
        let state = conn
            .process_new_packets()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if conn.wants_write() {
            conn.write_tls(socket)?;
        }
        if state.plaintext_bytes_to_read() > 0 {
            Ok(TlsReady::Plaintext)
        } else if state.peer_has_closed() {
            Ok(TlsReady::Eof)
        } else {
            Ok(TlsReady::NeedMore)
        }
    }
}

impl Read for TransportStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &mut self.conn {
            None => self.socket.read(buf),
            Some(conn) => rustls::Stream::new(conn, &mut self.socket).read(buf),
        }
    }
}

impl Write for TransportStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match &mut self.conn {
            None => self.socket.write(buf),
            Some(conn) => rustls::Stream::new(conn, &mut self.socket).write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.conn {
            None => self.socket.flush(),
            Some(conn) => rustls::Stream::new(conn, &mut self.socket).flush(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_worker(
    pool: Arc<Pool>,
    generation: u64,
    entry: Arc<SocketEntry>,
    mut wake_rx: PipeReader,
    resolver: Resolver,
    server_name: String,
    port: u16,
    authority: String,
    path: String,
    tls_session: Option<ClientConnection>,
    broker_header: Option<(String, Zeroizing<Vec<u8>>)>,
    limit: usize,
    first_call_deadline: Instant,
) {
    let _guard = WorkerGuard {
        pool,
        generation,
        entry: Arc::clone(&entry),
    };

    if entry.cancelled.load(Ordering::Acquire) {
        entry.finish_all_before_create("cancelled before connect");
        return;
    }

    let addresses = match server_name.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => resolver.addresses(&server_name, port),
    };
    if addresses.is_empty() {
        entry.finish_all_before_create(&format!(
            "{NAME_NOT_RESOLVED}: the name of the destination {server_name:?} has no address"
        ));
        return;
    }

    let upgrade_deadline = first_call_deadline.min(entry.lifetime_until);
    let socket = match connect_to(
        &addresses,
        upgrade_deadline,
        &mut wake_rx,
        &entry.wake_pending,
        &entry.cancelled,
    ) {
        Ok(s) => s,
        Err(why) => {
            entry.finish_all_before_create(&why);
            return;
        }
    };
    if !entry.hold_tcp(&socket) {
        entry.finish_all_before_create("cancelled during connect");
        return;
    }

    // The same fenced socket carries TLS handshake records, the upgrade,
    // control replies and every message, including on a reused connection.
    let mut transport = TransportStream {
        socket: Bounded {
            socket,
            until: upgrade_deadline,
            wrote: false,
        },
        conn: tls_session,
    };
    if let Some(conn) = &mut transport.conn {
        while conn.is_handshaking() {
            if entry.cancelled.load(Ordering::Acquire) {
                entry.finish_all_before_create("cancelled during tls handshake");
                return;
            }
            if let Err(e) = conn.complete_io(&mut transport.socket) {
                entry.finish_all_before_create(&no_session(&server_name, &e));
                return;
            }
        }
    }

    let header_ref = broker_header
        .as_ref()
        .map(|(name, value)| (name.as_str(), value.as_slice()));
    let ws = WsDuplex::upgrade(
        transport,
        &authority,
        &path,
        header_ref,
        limit,
        Arc::clone(&entry.cancelled),
        upgrade_deadline,
    );
    // Wipe the broker login header immediately after the 101 upgrade completes or fails.
    drop(broker_header);

    let mut ws = match ws {
        Ok(ws) => ws,
        Err(e) => {
            entry.finish_all_before_create(&format!("websocket upgrade failed ({e:?})"));
            return;
        }
    };

    // Transition to Open and notify waiting call(s).
    {
        let mut shared = entry.inner();
        shared.phase = Phase::Open;
        for slot in shared.calls.values_mut() {
            if !slot.done {
                slot.inbox.push_back(DuplexEvent::Open { reused: false });
            }
        }
    }

    // Single-reader + outbound-write pump loop.
    loop {
        if entry.cancelled.load(Ordering::Acquire) {
            return;
        }
        let now = Instant::now();
        if now >= entry.lifetime_until {
            entry.finish_all_cut("duplex socket lifetime expired");
            return;
        }

        // Enforce per-call deadlines and drain queued outbound messages.
        let (to_send, next_deadline, close_on_deadline) = {
            let mut shared = entry.inner();
            let mut expired_any = false;
            for slot in shared.calls.values_mut() {
                if !slot.done && now >= slot.deadline {
                    slot.done = true;
                    slot.inbox.push_back(DuplexEvent::End(DuplexEnd::Cancelled));
                    expired_any = true;
                }
            }
            shared
                .calls
                .retain(|_, slot| !slot.done || !slot.inbox.is_empty());
            let close_on_deadline = expired_any && !entry.correlated;
            let to_send: Vec<OutboundMsg> = shared.outbound.drain(..).collect();
            let earliest_call = shared
                .calls
                .values()
                .filter(|s| !s.done)
                .map(|s| s.deadline)
                .min();
            let next_deadline =
                earliest_call.map_or(entry.lifetime_until, |d| d.min(entry.lifetime_until));
            (to_send, next_deadline, close_on_deadline)
        };
        if close_on_deadline {
            entry.finish_all_cut("duplex call deadline expired");
            return;
        }

        let io_deadline = if entry.correlated {
            entry.lifetime_until
        } else {
            next_deadline
        };
        ws.set_deadline(io_deadline);
        if let Some(stream) = ws.stream_mut() {
            stream.set_deadline(io_deadline);
        }

        for OutboundMsg {
            permit,
            token,
            message: msg,
            committed,
        } in to_send
        {
            if !entry.should_send_outbound(token, committed) {
                continue;
            }
            let Some(write_res) = permit.run(|| match &msg {
                Message::Text(text) => ws.write_text(text),
                Message::Binary(bytes) => ws.write_binary(bytes),
            }) else {
                entry.finish_all_cut("revoked before frame write");
                return;
            };
            if let Err(e) = write_res {
                entry.finish_all_cut(&format!("duplex write failed ({e:?})"));
                return;
            }
        }

        // Wait until either buffered data exists, the socket is readable, wake_rx fires, or
        // the next deadline arrives.
        let has_buffered =
            ws.has_buffered() || ws.stream_mut().is_some_and(TransportStream::has_plaintext);
        if !has_buffered {
            let Some(tcp) = ws.stream_mut().map(|s| s.tcp()) else {
                entry.finish_all_cut("duplex stream closed");
                return;
            };
            let Some(remaining) = left(next_deadline) else {
                continue;
            };
            let wait = remaining.min(Duration::from_millis(250));
            match poll_socket_or_wake(tcp, &mut wake_rx, &entry.wake_pending, wait) {
                Ok(PollReady::WakeOnly) => continue,
                Ok(PollReady::Timeout) => continue,
                Ok(PollReady::Socket) => {
                    if let Some(stream) = ws.stream_mut() {
                        match stream.pump_tls_ready() {
                            Ok(TlsReady::NeedMore) => continue,
                            Ok(TlsReady::Plaintext) | Ok(TlsReady::Eof) => {}
                            Err(e) => {
                                entry.finish_all_cut(&format!("tls read error ({})", e.kind()));
                                return;
                            }
                        }
                    }
                }
                Err(e) => {
                    entry.finish_all_cut(&format!("poll error ({})", e.kind()));
                    return;
                }
            }
        }

        // Read one WebSocket message or yield on an inter-message Ping/Pong control frame.
        match ws.read_step() {
            Ok(ReadStep::Control) => continue,
            Ok(ReadStep::Message(ws_msg)) => {
                let msg = match ws_msg {
                    WsMessage::Text(s) => Message::Text(s),
                    WsMessage::Binary(b) => Message::Binary(b),
                };
                if let Err(why) = entry.deliver_inbound(msg) {
                    entry.finish_all_cut(why);
                    return;
                }
            }
            Ok(ReadStep::Closed) => {
                entry.finish_all_closed();
                return;
            }
            Err(websocket::Error::Cancelled) => {
                entry.finish_all_cut("cancelled");
                return;
            }
            Err(e) => {
                entry.finish_all_cut(&format!("duplex read failed ({e:?})"));
                return;
            }
        }
    }
}

enum PollReady {
    Socket,
    WakeOnly,
    Timeout,
}

#[cfg(target_os = "linux")]
mod linux_poll {
    use super::{PollReady, left};
    use std::io::{self, PipeReader, Read};
    use std::net::{SocketAddr, TcpStream};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    const AF_INET: i32 = 2;
    const AF_INET6: i32 = 10;
    const SOCK_STREAM: i32 = 1;
    const SOCK_NONBLOCK: i32 = 0o4000;
    const SOCK_CLOEXEC: i32 = 0o2_000_000;
    const POLLIN: i16 = 0x0001;
    const POLLOUT: i16 = 0x0004;
    const POLLERR: i16 = 0x0008;
    const POLLHUP: i16 = 0x0010;
    const POLLNVAL: i16 = 0x0020;
    const EINPROGRESS: i32 = 115;

    #[repr(C)]
    struct SockAddrIn {
        sin_family: u16,
        sin_port: u16,
        sin_addr: [u8; 4],
        sin_zero: [u8; 8],
    }

    #[repr(C)]
    struct SockAddrIn6 {
        sin6_family: u16,
        sin6_port: u16,
        sin6_flowinfo: u32,
        sin6_addr: [u8; 16],
        sin6_scope_id: u32,
    }

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }

    #[allow(unsafe_code)] // C library socket, connect, and poll calls (workspace keeps no libc)
    unsafe extern "C" {
        fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
        fn connect(fd: i32, addr: *const u8, len: u32) -> i32;
        fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
    }

    pub(super) fn connect_to(
        addresses: &[SocketAddr],
        until: Instant,
        wake_rx: &mut PipeReader,
        wake_pending: &AtomicBool,
        cancelled: &AtomicBool,
    ) -> Result<TcpStream, String> {
        let mut why = String::from("no connection");
        for (tried, &address) in addresses.iter().enumerate() {
            if cancelled.load(Ordering::Acquire) {
                return Err("cancelled before connect".to_string());
            }
            let remaining =
                left(until).ok_or_else(|| "the deadline ran out before connecting".to_string())?;
            let left_count = u32::try_from(addresses.len() - tried).unwrap_or(u32::MAX);
            let attempt_until = (Instant::now() + remaining / left_count).min(until);
            match connect_one(address, attempt_until, wake_rx, wake_pending, cancelled) {
                Ok(stream) => return Ok(stream),
                Err(e) if cancelled.load(Ordering::Acquire) => {
                    return Err(format!("cancelled before connect ({})", e.kind()));
                }
                Err(e) => why = format!("no connection: {}", e.kind()),
            }
        }
        Err(why)
    }

    fn connect_one(
        address: SocketAddr,
        until: Instant,
        wake_rx: &mut PipeReader,
        wake_pending: &AtomicBool,
        cancelled: &AtomicBool,
    ) -> io::Result<TcpStream> {
        let domain = match address {
            SocketAddr::V4(_) => AF_INET,
            SocketAddr::V6(_) => AF_INET6,
        };
        let stream = nonblocking_tcp_socket(domain)?;
        let failure = super::super::at_socket(|| {
            (connect_raw(stream.as_raw_fd(), address) != 0).then(io::Error::last_os_error)
        })?;
        if let Some(err) = failure {
            if err.raw_os_error() != Some(EINPROGRESS) && err.kind() != io::ErrorKind::Interrupted {
                return Err(err);
            }
            loop {
                if cancelled.load(Ordering::Acquire) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let Some(wait) = left(until) else {
                    return Err(io::ErrorKind::TimedOut.into());
                };
                let mut fds = [
                    PollFd {
                        fd: stream.as_raw_fd(),
                        events: POLLOUT,
                        revents: 0,
                    },
                    PollFd {
                        fd: wake_rx.as_raw_fd(),
                        events: POLLIN,
                        revents: 0,
                    },
                ];
                let ready = poll_once(&mut fds, timeout_ms(wait))?;
                if fds[1].revents & POLLIN != 0 {
                    let mut drain = [0u8; 64];
                    let _ = wake_rx.read(&mut drain);
                    wake_pending.store(false, Ordering::SeqCst);
                }
                if cancelled.load(Ordering::Acquire) || (fds[1].revents & POLLHUP != 0) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                if ready > 0 && fds[0].revents != 0 {
                    if fds[0].revents & POLLNVAL != 0 {
                        return Err(io::ErrorKind::InvalidInput.into());
                    }
                    if let Some(err) = stream.take_error()? {
                        return Err(err);
                    }
                    if fds[0].revents & (POLLERR | POLLHUP) != 0 && fds[0].revents & POLLOUT == 0 {
                        return Err(io::ErrorKind::ConnectionRefused.into());
                    }
                    break;
                }
            }
        }
        stream.set_nonblocking(false)?;
        Ok(stream)
    }

    #[allow(unsafe_code)]
    fn nonblocking_tcp_socket(domain: i32) -> io::Result<TcpStream> {
        // SAFETY: scalar integer arguments; fd transferred directly to OwnedFd.
        let fd = unsafe { socket(domain, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: newly created unique fd.
        let owned = unsafe { OwnedFd::from_raw_fd(fd) };
        Ok(TcpStream::from(owned))
    }

    #[allow(unsafe_code)]
    fn connect_raw(fd: RawFd, address: SocketAddr) -> i32 {
        match address {
            SocketAddr::V4(v4) => {
                let raw = SockAddrIn {
                    sin_family: AF_INET as u16,
                    sin_port: v4.port().to_be(),
                    sin_addr: v4.ip().octets(),
                    sin_zero: [0; 8],
                };
                // SAFETY: valid stack sockaddr_in for duration of syscall.
                unsafe { connect(fd, (&raw const raw).cast(), size_of::<SockAddrIn>() as u32) }
            }
            SocketAddr::V6(v6) => {
                let raw = SockAddrIn6 {
                    sin6_family: AF_INET6 as u16,
                    sin6_port: v6.port().to_be(),
                    sin6_flowinfo: v6.flowinfo().to_be(),
                    sin6_addr: v6.ip().octets(),
                    sin6_scope_id: v6.scope_id(),
                };
                // SAFETY: valid stack sockaddr_in6 for duration of syscall.
                unsafe { connect(fd, (&raw const raw).cast(), size_of::<SockAddrIn6>() as u32) }
            }
        }
    }

    pub(super) fn poll_socket_or_wake(
        socket: &TcpStream,
        wake_rx: &mut PipeReader,
        wake_pending: &AtomicBool,
        wait: Duration,
    ) -> io::Result<PollReady> {
        let mut fds = [
            PollFd {
                fd: socket.as_raw_fd(),
                events: POLLIN,
                revents: 0,
            },
            PollFd {
                fd: wake_rx.as_raw_fd(),
                events: POLLIN,
                revents: 0,
            },
        ];
        let ready = poll_once(&mut fds, timeout_ms(wait))?;
        if ready == 0 {
            return Ok(PollReady::Timeout);
        }
        if fds[1].revents & POLLIN != 0 {
            let mut drain = [0u8; 64];
            let _ = wake_rx.read(&mut drain);
            wake_pending.store(false, Ordering::SeqCst);
        }
        if fds[1].revents & POLLHUP != 0 {
            return Ok(PollReady::WakeOnly);
        }
        if fds[0].revents & (POLLIN | POLLHUP | POLLERR | POLLNVAL) != 0 {
            Ok(PollReady::Socket)
        } else {
            Ok(PollReady::WakeOnly)
        }
    }

    #[allow(unsafe_code)]
    fn poll_once(fds: &mut [PollFd], timeout: i32) -> io::Result<i32> {
        loop {
            // SAFETY: `fds` slice is valid for `fds.len()` elements during the poll(2) call.
            let rc = unsafe { poll(fds.as_mut_ptr(), fds.len(), timeout) };
            if rc >= 0 {
                return Ok(rc);
            }
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::Interrupted {
                return Err(err);
            }
        }
    }

    fn timeout_ms(wait: Duration) -> i32 {
        let ms = wait.as_millis();
        if ms == 0 {
            1
        } else {
            i32::try_from(ms).unwrap_or(i32::MAX)
        }
    }
}

#[cfg(target_os = "linux")]
use linux_poll::{connect_to, poll_socket_or_wake};

#[cfg(not(target_os = "linux"))]
mod fallback_poll {
    use super::super::connect::connect_one;
    use super::{PollReady, left};
    use std::io::{self, PipeReader, Read};
    use std::net::{SocketAddr, TcpStream};
    use std::os::fd::AsFd;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    pub(super) fn connect_to(
        addresses: &[SocketAddr],
        until: Instant,
        wake_rx: &mut PipeReader,
        wake_pending: &AtomicBool,
        cancelled: &AtomicBool,
    ) -> Result<TcpStream, String> {
        let wake_rx = &*wake_rx;
        // A wake for a queued message is taken, and the connect goes on.
        let stopped = || {
            let _ = (&*wake_rx).read(&mut [0; 64]);
            wake_pending.store(false, Ordering::SeqCst);
            cancelled.load(Ordering::Acquire)
        };
        let mut why = String::from("no connection");
        for (tried, &address) in addresses.iter().enumerate() {
            if cancelled.load(Ordering::Acquire) {
                return Err("cancelled before connect".to_string());
            }
            let remaining =
                left(until).ok_or_else(|| "the deadline ran out before connecting".to_string())?;
            let left_count = u32::try_from(addresses.len() - tried).unwrap_or(u32::MAX);
            let attempt_until = (Instant::now() + remaining / left_count).min(until);
            match connect_one(address, attempt_until, wake_rx.as_fd(), stopped) {
                Ok(stream) => return Ok(stream),
                Err(e) if cancelled.load(Ordering::Acquire) => {
                    return Err(format!("cancelled before connect ({})", e.kind()));
                }
                Err(e) => why = format!("no connection: {}", e.kind()),
            }
        }
        Err(why)
    }

    #[cfg(unix)]
    pub(super) fn poll_socket_or_wake(
        socket: &TcpStream,
        wake_rx: &mut PipeReader,
        wake_pending: &AtomicBool,
        wait: Duration,
    ) -> io::Result<PollReady> {
        use std::os::fd::AsRawFd;

        const POLLIN: i16 = 0x0001;
        const POLLERR: i16 = 0x0008;
        const POLLHUP: i16 = 0x0010;
        const POLLNVAL: i16 = 0x0020;

        #[repr(C)]
        struct PollFd {
            fd: i32,
            events: i16,
            revents: i16,
        }

        #[allow(unsafe_code)]
        unsafe extern "C" {
            fn poll(fds: *mut PollFd, nfds: u32, timeout: i32) -> i32;
        }

        let mut fds = [
            PollFd {
                fd: socket.as_raw_fd(),
                events: POLLIN,
                revents: 0,
            },
            PollFd {
                fd: wake_rx.as_raw_fd(),
                events: POLLIN,
                revents: 0,
            },
        ];
        let timeout = i32::try_from(wait.as_millis().max(1)).unwrap_or(i32::MAX);
        #[allow(unsafe_code)]
        let ready = loop {
            let rc = unsafe { poll(fds.as_mut_ptr(), 2, timeout) };
            if rc >= 0 {
                break rc;
            }
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::Interrupted {
                return Err(err);
            }
        };
        if ready == 0 {
            return Ok(PollReady::Timeout);
        }
        if fds[1].revents & POLLIN != 0 {
            let mut drain = [0u8; 64];
            let _ = wake_rx.read(&mut drain);
            wake_pending.store(false, Ordering::SeqCst);
        }
        if fds[1].revents & POLLHUP != 0 {
            return Ok(PollReady::WakeOnly);
        }
        if fds[0].revents & (POLLIN | POLLHUP | POLLERR | POLLNVAL) != 0 {
            Ok(PollReady::Socket)
        } else {
            Ok(PollReady::WakeOnly)
        }
    }

    #[cfg(not(unix))]
    pub(super) fn poll_socket_or_wake(
        socket: &TcpStream,
        _wake_rx: &mut PipeReader,
        wake_pending: &AtomicBool,
        wait: Duration,
    ) -> io::Result<PollReady> {
        let mut byte = [0u8; 1];
        socket.set_read_timeout(Some(wait.min(Duration::from_millis(10))))?;
        match socket.peek(&mut byte) {
            Ok(_) => Ok(PollReady::Socket),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                if wake_pending.swap(false, Ordering::SeqCst) {
                    Ok(PollReady::WakeOnly)
                } else {
                    Ok(PollReady::Timeout)
                }
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(not(target_os = "linux"))]
use fallback_poll::{connect_to, poll_socket_or_wake};

#[cfg(test)]
mod tests {
    use super::super::{Network, Resolver};
    use super::*;
    use core_base::fingerprint::Purpose;
    use core_pack_api::decls::setting::Value;
    use core_pack_api::outside::socket::SocketTerms;

    fn endpoint(url: &str) -> Endpoint {
        let entry = [("url", url), ("transport", "sse")];
        let entry = entry.map(|(key, text)| (key.to_string(), Value::Text(text.to_string())));
        Endpoint::parse(&Value::Map(entry.into())).unwrap()
    }

    fn act() -> Id {
        Id::of(Purpose::new("test.host.duplex"), &[b"one act"])
    }

    fn port() -> HttpPort {
        HttpPort::new(Network {
            deadline: Duration::from_secs(5),
            largest_answer: 1_024,
            resolver: Resolver::Fixed(BTreeMap::new()),
            ..Network::reaching_nothing()
        })
    }

    fn wire(endpoint: &Endpoint, path: &str) -> Vec<u8> {
        let request = WireRequest {
            act: act(),
            number: 0,
            destination: endpoint.host.clone(),
            method: "GET".into(),
            path: path.into(),
            query: Vec::new(),
            headers: Vec::new(),
            header: Some(("authorization".into(), b"Bearer stand-in".to_vec())),
            payload: Vec::new(),
            is_look_up: false,
            within_ms: Some(5_000),
        };
        postcard::to_allocvec(&request).unwrap()
    }

    fn with_terms(mut endpoint: Endpoint) -> Endpoint {
        endpoint.socket = Some(SocketTerms {
            rotate_ms: 1_000,
            lifetime_ms: 60_000,
            max_active: 1,
            stream_lanes: false,
        });
        endpoint
    }

    // Guards against the broker login leaving in the clear in a duplex upgrade to a named host.
    #[test]
    fn a_duplex_upgrade_in_the_clear_reaches_a_literal_loopback_alone_never_a_name() {
        let mut endpoint = endpoint("https://mail.example:8443/infer/v1");
        endpoint.tls = false;
        let endpoint = with_terms(endpoint);
        let mut conn = connect(
            &port(),
            &Pool::new(),
            &endpoint,
            1,
            act(),
            1_024,
            &wire(&endpoint, "/infer/v1/chat"),
        );
        let events = conn.poll();
        assert!(
            matches!(&events[..], [DuplexEvent::End(DuplexEnd::BeforeCreate { why })] if why.contains("in the clear") && why.contains("never a name")),
            "{events:?}"
        );
    }

    #[test]
    fn p04_http_named_and_duplex_worker_fence() {
        use super::super::{WorkerPermit, named};
        use core_gate::effect::SendOutcome;
        use std::net::TcpListener;
        use std::sync::Barrier;

        let http = port();
        let endpoint = with_terms(endpoint("http://127.0.0.1:19090/api"));
        let bytes = wire(&endpoint, "/api/one");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let permit = WorkerPermit::capture();
        let until = Instant::now() + http.network.deadline;
        let pool = Pool::new();
        let (_reader, writer) = std::io::pipe().unwrap();
        let parsed = parse_connect_request(&http, &endpoint, 1024, &bytes).unwrap();
        let entry = SocketEntry::new(&parsed, writer);
        entry.watch(&permit);
        entry.inner().phase = Phase::Open;
        entry.inner().calls.clear();
        pool.lock().sockets.insert(7, entry.clone());
        let mut warm = connect(&http, &pool, &endpoint, 7, act(), 1024, &bytes);
        assert_eq!(warm.poll(), [DuplexEvent::Open { reused: true }]);
        warm.send(Message::Text("create".into())).unwrap();
        warm.send(Message::Text("frame".into())).unwrap();
        assert_eq!(entry.inner().outbound.len(), 2);

        // Freeze the common HTTP/named writer and the upgraded socket after
        // connect. Revocation must reach both before either worker is resumed.
        let ready = Barrier::new(2);
        let resume = Barrier::new(2);
        std::thread::scope(|s| {
            s.spawn(|| {
                let (socket, _guard) = named::connected(&permit, "localhost", &[addr], until)
                    .ok()
                    .unwrap();
                let mut request = Bounded {
                    socket,
                    until,
                    wrote: false,
                };
                let socket = TcpStream::connect(addr).unwrap();
                assert!(entry.hold_tcp(&socket));
                let mut ws = TransportStream {
                    socket: Bounded {
                        socket,
                        until,
                        wrote: false,
                    },
                    conn: None,
                };
                assert!(permit.live());
                ready.wait();
                resume.wait();
                assert!(request.write_all(b"POST / HTTP/1.1").is_err());
                assert!(ws.write_all(b"upgrade or frame").is_err());
                assert_eq!(permit.send(&http, act(), &bytes), SendOutcome::Unknown);
                assert!(named::connected(&permit, "fallback", &[addr], until).is_err());
            });
            ready.wait();
            permit.stop.stop();
            assert!(entry.cancelled.load(Ordering::Acquire));
            assert!(entry.inner().outbound.is_empty());
            resume.wait();
        });
        assert!(warm.send(Message::Text("late".into())).is_err());
        let mut next = connect(&http, &pool, &endpoint, 7, act(), 1024, &bytes);
        assert!(matches!(
            &next.poll()[..],
            [DuplexEvent::End(DuplexEnd::BeforeCreate { .. })]
        ));
        for _ in 0..2 {
            let mut received = Vec::new();
            listener
                .accept()
                .unwrap()
                .0
                .read_to_end(&mut received)
                .unwrap();
            assert!(received.is_empty());
        }
        listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err(), "no new connection for fallback");
    }

    // Guards against messages for one destination going over another destination's warm socket.
    #[test]
    fn a_pooled_duplex_socket_is_reused_only_for_the_exact_endpoint_it_was_admitted_to() {
        let endpoint = with_terms(endpoint("http://127.0.0.1:19090/api"));
        let entry = Arc::new(SocketEntry {
            endpoint_key: EndpointKey {
                host: endpoint.host.clone(),
                server_name: endpoint.server_name.clone(),
                port: endpoint.port,
                tls: endpoint.tls,
                path: "/api/one".into(),
            },
            max_message_bytes: 1_024,
            lifetime_until: Instant::now() + Duration::from_secs(60),
            correlated: false,
            max_active: 1,
            cancelled: Arc::new(AtomicBool::new(false)),
            wake_pending: AtomicBool::new(false),
            wake_tx: Mutex::new(None),
            tcp_shutdown: Mutex::new(None),
            shared: Mutex::new(Shared {
                phase: Phase::Open,
                next_token: 1,
                calls: BTreeMap::new(),
                outbound: VecDeque::new(),
            }),
        });
        let pool = Pool::new();
        pool.lock().sockets.insert(7, Arc::clone(&entry));
        let http = port();
        let mut wrong = connect(
            &http,
            &pool,
            &endpoint,
            7,
            act(),
            1_024,
            &wire(&endpoint, "/api/other"),
        );
        let events = wrong.poll();
        assert!(
            matches!(&events[..], [DuplexEvent::End(DuplexEnd::BeforeCreate { why })] if why.contains("does not match the admitted endpoint")),
            "{events:?}"
        );
        let mut right = connect(
            &http,
            &pool,
            &endpoint,
            7,
            act(),
            1_024,
            &wire(&endpoint, "/api/one"),
        );
        assert_eq!(right.poll(), vec![DuplexEvent::Open { reused: true }]);
    }
}
