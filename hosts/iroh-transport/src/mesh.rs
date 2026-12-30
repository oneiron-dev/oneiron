//! One machine's mesh: its iroh endpoint, the peers it may dial, the live connections, what arrived, and the path
//! receipts. Synchronous at its face; the network runs on the mesh's own runtime.

use crate::config::{MeshConfig, RelayChoice};
use crate::identity::{EndpointBinding, TransportIdentity};
use crate::receipt::{Outcome, PathKind, PathReceipt, ReceiptBook, Side};
use crate::roster::{Judgement, RosterDesk, Standing};
use crate::ticket::{PeerTicket, TicketFault};
use crate::wire;
use crate::{alpn, words};
use core_base::register::Refusal;
use core_machine::MachineId;
use core_secret::PublicKey;
use iroh::address_lookup::MemoryLookup;
use iroh::endpoint::{
    Accepting, BeforeConnectOutcome, Connection, ConnectionError, EndpointHooks, PathEvent,
    PathList, QuicTransportConfig, RecvStream, VarInt, presets,
};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, Watcher};
use n0_future::StreamExt;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::runtime::{Handle, Runtime};
use tokio::sync::{mpsc, watch};

/// The largest binding a peer may present on [`alpn::BIND`].
pub const LARGEST_BINDING: usize = 4096;

/// QUIC application close codes of the mesh (the reason bytes carry the word of [`crate::words`]).
const CLOSE_ACCEPTED: u32 = 1;
const CLOSE_FRAMING: u32 = 400;
const CLOSE_REFUSED: u32 = 403;
const CLOSE_DUPLICATE: u32 = 409;
const CLOSE_REVOKED: u32 = 410;
const CLOSE_STOPPING: u32 = 0;

/// The lane a frame travels on: interactive frames keep their order on one compressed stream; a bulk frame has a
/// stream of its own, so it never stands in front of an interactive one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Interactive,
    Bulk,
}

/// What the mesh carried, counted from its start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeshCounts {
    pub connections: u64,
    pub accepts_refused: u64,
    pub interactive_frames_out: u64,
    /// Plain bytes of the interactive blocks sent (frames and their lengths).
    pub interactive_plain_bytes_out: u64,
    /// The bytes those blocks took on the stream, after zstd.
    pub interactive_stored_bytes_out: u64,
    pub interactive_frames_in: u64,
    pub bulk_frames_out: u64,
    pub bulk_frames_in: u64,
    /// Bytes of bulk frames read so far, also of a frame not read whole yet.
    pub bulk_bytes_in: u64,
}

#[derive(Default)]
struct Counters {
    connections: AtomicU64,
    accepts_refused: AtomicU64,
    interactive_frames_out: AtomicU64,
    interactive_plain_bytes_out: AtomicU64,
    interactive_stored_bytes_out: AtomicU64,
    interactive_frames_in: AtomicU64,
    bulk_frames_out: AtomicU64,
    bulk_frames_in: AtomicU64,
    bulk_bytes_in: AtomicU64,
}

fn add(counter: &AtomicU64, n: usize) {
    counter.fetch_add(n as u64, Ordering::Relaxed);
}

/// Why a mesh did not start, or a ticket was not taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshFault(pub String);

impl fmt::Display for MeshFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<TicketFault> for MeshFault {
    fn from(fault: TicketFault) -> MeshFault {
        MeshFault(fault.to_string())
    }
}

struct Link {
    id: u64,
    conn: Connection,
    interactive: mpsc::UnboundedSender<Vec<u8>>,
    side: Side,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

struct Shared {
    me: MachineId,
    binding: EndpointBinding,
    endpoint: Endpoint,
    desk: Arc<RosterDesk>,
    receipts: Arc<Mutex<ReceiptBook>>,
    lookup: MemoryLookup,
    tickets: Mutex<BTreeMap<MachineId, PeerTicket>>,
    links: Mutex<BTreeMap<MachineId, Link>>,
    dialing: Mutex<BTreeSet<MachineId>>,
    presented: Mutex<BTreeSet<MachineId>>,
    inbound: Mutex<VecDeque<(MachineId, Vec<u8>)>>,
    counters: Counters,
    wake: Mutex<Option<Wake>>,
    bulk_hold: watch::Sender<bool>,
    next_link: AtomicU64,
    /// The machines a link to came up since the host last asked ([`Mesh::take_new_links`]).
    new_links: Mutex<Vec<MachineId>>,
    /// Set when the mesh stops: nothing is dialed any more.
    stopping: std::sync::atomic::AtomicBool,
    config: MeshConfig,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn short(endpoint: &EndpointId) -> String {
    endpoint.fmt_short().to_string()
}

fn note(
    receipts: &Mutex<ReceiptBook>,
    side: Side,
    endpoint: String,
    machine: Option<MachineId>,
    protocol: &[u8],
    outcome: Outcome,
) {
    lock(receipts).note(side, endpoint, machine, protocol, outcome);
}

/// The kind of the path a connection sends on now: its selected path, else any direct one.
fn kind_of(paths: &PathList<'_>) -> Option<PathKind> {
    let selected = paths.iter().find(|p| p.is_selected());
    let path = selected
        .or_else(|| paths.iter().find(|p| p.is_ip()))
        .or_else(|| paths.iter().next())?;
    Some(if path.is_relay() {
        PathKind::Relayed
    } else {
        PathKind::Direct
    })
}

fn close_word(reason: &ConnectionError) -> String {
    match reason {
        ConnectionError::ApplicationClosed(close) if !close.reason.is_empty() => {
            String::from_utf8_lossy(&close.reason).into_owned()
        }
        _ => words::CONNECTION_ENDED.to_string(),
    }
}

impl Shared {
    fn wake_host(&self) {
        let wake = lock(&self.wake).clone();
        if let Some(wake) = wake {
            wake();
        }
    }
    fn note(
        &self,
        side: Side,
        endpoint: String,
        machine: Option<MachineId>,
        protocol: &[u8],
        outcome: Outcome,
    ) {
        note(&self.receipts, side, endpoint, machine, protocol, outcome);
    }
    /// Closes a connection that is not admitted, before any stream of it is read, and keeps the refusal.
    fn refuse(&self, side: Side, conn: &Connection, word: &str) {
        conn.close(VarInt::from_u32(CLOSE_REFUSED), word.as_bytes());
        add(&self.counters.accepts_refused, 1);
        let remote = conn.remote_id();
        self.note(
            side,
            short(&remote),
            self.desk.machine_of(&remote),
            conn.alpn(),
            Outcome::Refused(word.to_string()),
        );
    }
    /// Takes an admitted connection in as the machine's link: one interactive writer, a reader of every stream the
    /// peer opens, a watcher of its path and one of its end. Of two live connections between the same two machines
    /// the one dialed by the lower machine id stays, on both sides alike.
    fn install(
        self: &Arc<Self>,
        machine: MachineId,
        conn: Connection,
        side: Side,
        first: Option<RecvStream>,
    ) {
        let id = self.next_link.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::unbounded_channel();
        {
            let mut links = lock(&self.links);
            if let Some(old) = links.get(&machine)
                && old.conn.close_reason().is_none()
            {
                let dialer = |s: Side| if s == Side::Dialed { self.me } else { machine };
                if dialer(side) != dialer(old.side) && dialer(side) > dialer(old.side) {
                    conn.close(
                        VarInt::from_u32(CLOSE_DUPLICATE),
                        words::DUPLICATE_CONNECTION.as_bytes(),
                    );
                    drop(links);
                    let outcome = Outcome::Refused(words::DUPLICATE_CONNECTION.into());
                    self.note(
                        side,
                        short(&conn.remote_id()),
                        Some(machine),
                        alpn::REPLICA,
                        outcome,
                    );
                    return;
                }
                // The displaced link's close is kept here: its watcher finds another link in its place and keeps none.
                old.conn.close(
                    VarInt::from_u32(CLOSE_DUPLICATE),
                    words::DUPLICATE_CONNECTION.as_bytes(),
                );
                let outcome = Outcome::Closed(words::DUPLICATE_CONNECTION.into());
                self.note(
                    old.side,
                    short(&old.conn.remote_id()),
                    Some(machine),
                    alpn::REPLICA,
                    outcome,
                );
            } else if let Some(old) = links.get(&machine)
                && let Some(reason) = old.conn.close_reason()
            {
                // A link that ended and whose watcher has not run yet: its close is kept here, as the watcher will
                // find this link in its place.
                let outcome = Outcome::Closed(close_word(&reason));
                self.note(
                    old.side,
                    short(&old.conn.remote_id()),
                    Some(machine),
                    alpn::REPLICA,
                    outcome,
                );
            }
            if let Err(word) = self.desk.admits_machine(machine, alpn::REPLICA) {
                drop(links);
                self.refuse(side, &conn, &word);
                return;
            }
            links.insert(
                machine,
                Link {
                    id,
                    conn: conn.clone(),
                    interactive: tx,
                    side,
                },
            );
        }
        let path = kind_of(&conn.paths()).unwrap_or(PathKind::Direct);
        add(&self.counters.connections, 1);
        lock(&self.new_links).push(machine);
        self.note(
            side,
            short(&conn.remote_id()),
            Some(machine),
            alpn::REPLICA,
            Outcome::Connected(path),
        );
        tokio::spawn(write_interactive(conn.clone(), rx));
        tokio::spawn(read_streams(self.clone(), conn.clone(), machine, first));
        tokio::spawn(watch_paths(self.clone(), conn.clone(), machine, side));
        tokio::spawn(watch_close(self.clone(), conn, machine, id, side));
        self.wake_host();
    }
    /// Keeps frames that arrived from `machine`, while it is admitted: what comes after its revocation is dropped.
    fn deliver(&self, machine: MachineId, frames: Vec<Vec<u8>>) {
        {
            let mut inbound = lock(&self.inbound);
            if self.desk.admits_machine(machine, alpn::REPLICA).is_err() {
                return;
            }
            inbound.extend(frames.into_iter().map(|frame| (machine, frame)));
        }
        self.wake_host();
    }
    /// Cuts a machine that fell out of the roster: its connection closed with the revocation's word (every stream
    /// with it, a bulk write blocked on it too), what it handed and was not taken yet dropped.
    fn revoke(&self, machine: MachineId) {
        let link = lock(&self.links).remove(&machine);
        lock(&self.inbound).retain(|(from, _)| *from != machine);
        lock(&self.presented).remove(&machine);
        if let Some(link) = link {
            link.conn.close(
                VarInt::from_u32(CLOSE_REVOKED),
                words::MACHINE_REVOKED.as_bytes(),
            );
            self.note(
                link.side,
                short(&link.conn.remote_id()),
                Some(machine),
                alpn::REPLICA,
                Outcome::Closed(words::MACHINE_REVOKED.into()),
            );
        }
    }
    /// Dials the machine in the background, once at a time.
    fn start_dial(self: &Arc<Self>, to: MachineId) {
        if self.stopping.load(Ordering::Relaxed) || !lock(&self.dialing).insert(to) {
            return;
        }
        let shared = self.clone();
        tokio::spawn(async move {
            shared.dial(to).await;
            lock(&shared.dialing).remove(&to);
            shared.wake_host();
        });
    }
    /// Presents this machine's binding to the peer at `addr` on [`alpn::BIND`]; the peer closes the connection with
    /// its roster's word.
    async fn present_binding(&self, addr: EndpointAddr) -> Result<(), String> {
        let conn = self
            .endpoint
            .connect(addr, alpn::BIND)
            .await
            .map_err(|_| words::DIAL_FAILED.to_string())?;
        let mut send = conn.open_uni().await.map_err(|e| close_word(&e))?;
        let bytes = postcard::to_allocvec(&self.binding).expect("a binding encodes");
        send.write_all(&bytes)
            .await
            .map_err(|_| words::DIAL_FAILED.to_string())?;
        let _ = send.finish();
        match conn.closed().await {
            ConnectionError::ApplicationClosed(close)
                if close.error_code == VarInt::from_u32(CLOSE_ACCEPTED) =>
            {
                Ok(())
            }
            other => Err(close_word(&other)),
        }
    }
    /// Dials a machine: presents the binding once, then opens the replica protocol and waits for the peer's first
    /// stream, the sign that its `on_accepting` admitted this machine (a refused dial ends in the peer's word).
    async fn dial(self: &Arc<Self>, to: MachineId) {
        let Some(ticket) = lock(&self.tickets).get(&to).cloned() else {
            self.note(
                Side::Dialed,
                "-".into(),
                Some(to),
                alpn::REPLICA,
                Outcome::Refused(words::NO_ROUTE.into()),
            );
            return;
        };
        let Ok(addr) = ticket.endpoint_addr() else {
            self.note(
                Side::Dialed,
                "-".into(),
                Some(to),
                alpn::REPLICA,
                Outcome::Refused(words::NO_ROUTE.into()),
            );
            return;
        };
        let endpoint = short(&addr.id);
        let deadline = tokio::time::Instant::now() + self.config.dial_wait;
        if !lock(&self.presented).contains(&to) {
            match tokio::time::timeout_at(deadline, self.present_binding(addr.clone())).await {
                Ok(Ok(())) => {
                    lock(&self.presented).insert(to);
                }
                Ok(Err(word)) => {
                    return self.note(
                        Side::Dialed,
                        endpoint,
                        Some(to),
                        alpn::BIND,
                        Outcome::Refused(word),
                    );
                }
                Err(_) => {
                    return self.note(
                        Side::Dialed,
                        endpoint,
                        Some(to),
                        alpn::BIND,
                        Outcome::Refused(words::DIAL_FAILED.into()),
                    );
                }
            }
        }
        let conn =
            match tokio::time::timeout_at(deadline, self.endpoint.connect(addr, alpn::REPLICA))
                .await
            {
                Ok(Ok(conn)) => conn,
                _ => {
                    return self.note(
                        Side::Dialed,
                        endpoint,
                        Some(to),
                        alpn::REPLICA,
                        Outcome::Refused(words::DIAL_FAILED.into()),
                    );
                }
            };
        let admitted = tokio::time::timeout_at(deadline, async {
            tokio::select! {
                first = conn.accept_uni() => first.map_err(|e| close_word(&e)),
                reason = conn.closed() => Err(close_word(&reason)),
            }
        })
        .await
        .unwrap_or_else(|_| Err(words::DIAL_FAILED.to_string()));
        match admitted {
            Ok(first) => self.install(to, conn, Side::Dialed, Some(first)),
            Err(word) => {
                conn.close(VarInt::from_u32(CLOSE_STOPPING), b"");
                lock(&self.presented).remove(&to);
                self.note(
                    Side::Dialed,
                    endpoint,
                    Some(to),
                    alpn::REPLICA,
                    Outcome::Refused(word),
                );
            }
        }
    }
}

/// The first wait before a machine with a ticket is dialed again after a dial that did not connect, and the longest.
const REDIAL_FIRST: Duration = Duration::from_millis(250);
const REDIAL_LONGEST: Duration = Duration::from_secs(30);

/// Keeps every admitted machine with a ticket connected, whether or not the host has frames for it now: a joining
/// copy holds nothing to send before the vault's log arrives, and the machine that has the log may hold no ticket of
/// it. One dial at a time a machine; after a dial that did not connect, the wait doubles up to [`REDIAL_LONGEST`].
async fn keep_connected(shared: Arc<Shared>) {
    let mut next: BTreeMap<MachineId, (tokio::time::Instant, Duration)> = BTreeMap::new();
    loop {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let now = tokio::time::Instant::now();
        let ticketed: Vec<MachineId> = lock(&shared.tickets).keys().copied().collect();
        next.retain(|machine, _| ticketed.contains(machine));
        for machine in ticketed {
            let connected = lock(&shared.links)
                .get(&machine)
                .is_some_and(|l| l.conn.close_reason().is_none());
            if connected {
                next.remove(&machine);
                continue;
            }
            if shared.desk.admits_machine(machine, alpn::REPLICA).is_err()
                || lock(&shared.dialing).contains(&machine)
            {
                continue;
            }
            let (at, wait) = next.entry(machine).or_insert((now, REDIAL_FIRST));
            if now < *at {
                continue;
            }
            *at = now + *wait;
            *wait = (*wait * 2).min(REDIAL_LONGEST);
            shared.start_dial(machine);
        }
    }
}

async fn write_interactive(conn: Connection, mut blocks: mpsc::UnboundedReceiver<Vec<u8>>) {
    let Ok(mut send) = conn.open_uni().await else {
        return;
    };
    if send.write_all(&[wire::LANE_INTERACTIVE]).await.is_err() {
        return;
    }
    while let Some(block) = blocks.recv().await {
        if send.write_all(&block).await.is_err() {
            return;
        }
    }
    let _ = send.finish();
}

async fn write_bulk(shared: Arc<Shared>, conn: Connection, frame: Vec<u8>) {
    let Ok(mut send) = conn.open_uni().await else {
        return;
    };
    let mut head = vec![wire::LANE_BULK];
    head.extend_from_slice(&(frame.len() as u64).to_be_bytes());
    if send.write_all(&head).await.is_err() || send.write_all(&frame).await.is_err() {
        return;
    }
    if send.finish().is_ok() {
        add(&shared.counters.bulk_frames_out, 1);
    }
}

async fn read_streams(
    shared: Arc<Shared>,
    conn: Connection,
    machine: MachineId,
    first: Option<RecvStream>,
) {
    if let Some(first) = first {
        tokio::spawn(read_stream(shared.clone(), conn.clone(), machine, first));
    }
    while let Ok(recv) = conn.accept_uni().await {
        tokio::spawn(read_stream(shared.clone(), conn.clone(), machine, recv));
    }
}

fn framing_broken(conn: &Connection) {
    conn.close(
        VarInt::from_u32(CLOSE_FRAMING),
        words::FRAMING_BROKEN.as_bytes(),
    );
}

async fn read_stream(
    shared: Arc<Shared>,
    conn: Connection,
    machine: MachineId,
    mut recv: RecvStream,
) {
    let largest = shared.config.largest_frame;
    let mut lane = [0u8; 1];
    if recv.read_exact(&mut lane).await.is_err() {
        return;
    }
    match lane[0] {
        wire::LANE_INTERACTIVE => {
            let (mut batch, mut batch_bytes) = (Vec::new(), 0usize);
            loop {
                let mut header = [0u8; wire::BLOCK_HEADER];
                if recv.read_exact(&mut header).await.is_err() {
                    return;
                }
                let Some((codec, more, stored, plain)) = wire::read_header(&header, largest) else {
                    return framing_broken(&conn);
                };
                batch_bytes += plain;
                if batch_bytes > shared.config.largest_batch {
                    return framing_broken(&conn);
                }
                let mut bytes = vec![0u8; stored];
                if recv.read_exact(&mut bytes).await.is_err() {
                    return;
                }
                let Some(frames) = wire::decode_block(codec, bytes, plain) else {
                    return framing_broken(&conn);
                };
                batch.extend(frames);
                if !more {
                    add(&shared.counters.interactive_frames_in, batch.len());
                    shared.deliver(machine, std::mem::take(&mut batch));
                    batch_bytes = 0;
                }
            }
        }
        wire::LANE_BULK => {
            let mut length = [0u8; 8];
            if recv.read_exact(&mut length).await.is_err() {
                return;
            }
            let length = u64::from_be_bytes(length);
            if length > largest as u64 {
                return framing_broken(&conn);
            }
            let length = length as usize;
            let mut frame = Vec::with_capacity(length.min(16 << 20));
            let mut chunk = vec![0u8; 64 << 10];
            let mut hold = shared.bulk_hold.subscribe();
            while frame.len() < length {
                let want = chunk.len().min(length - frame.len());
                match recv.read(&mut chunk[..want]).await {
                    Ok(Some(n)) => {
                        frame.extend_from_slice(&chunk[..n]);
                        add(&shared.counters.bulk_bytes_in, n);
                    }
                    // A frame cut short is never handed on: no partial object is taken in.
                    _ => return,
                }
                while *hold.borrow_and_update() {
                    if hold.changed().await.is_err() {
                        break;
                    }
                }
            }
            add(&shared.counters.bulk_frames_in, 1);
            shared.deliver(machine, vec![frame]);
        }
        _ => framing_broken(&conn),
    }
}

/// Keeps a receipt of every change of the selected path, from the connection's own events (a snapshot after a lag).
async fn watch_paths(shared: Arc<Shared>, conn: Connection, machine: MachineId, side: Side) {
    let mut events = conn.path_events();
    let selected_now = |conn: &Connection| {
        conn.paths()
            .iter()
            .find(|p| p.is_selected())
            .map(|p| p.id())
    };
    let mut selected = selected_now(&conn);
    while let Some(event) = events.next().await {
        let now = match event {
            PathEvent::Selected {
                id, remote_addr, ..
            } => {
                if selected == Some(id) {
                    continue;
                }
                selected = Some(id);
                if remote_addr.is_relay() {
                    PathKind::Relayed
                } else {
                    PathKind::Direct
                }
            }
            PathEvent::Lagged { .. } => {
                let now_selected = selected_now(&conn);
                if now_selected == selected {
                    continue;
                }
                selected = now_selected;
                match kind_of(&conn.paths()) {
                    Some(now) => now,
                    None => continue,
                }
            }
            _ => continue,
        };
        shared.note(
            side,
            short(&conn.remote_id()),
            Some(machine),
            alpn::REPLICA,
            Outcome::PathChanged(now),
        );
    }
}

async fn watch_close(
    shared: Arc<Shared>,
    conn: Connection,
    machine: MachineId,
    id: u64,
    side: Side,
) {
    let reason = conn.closed().await;
    let was_live = {
        let mut links = lock(&shared.links);
        if links.get(&machine).is_some_and(|l| l.id == id) {
            links.remove(&machine);
            true
        } else {
            false
        }
    };
    if was_live {
        // A peer that comes back may have forgotten this machine's binding: it is presented again before a redial.
        lock(&shared.presented).remove(&machine);
        shared.note(
            side,
            short(&conn.remote_id()),
            Some(machine),
            alpn::REPLICA,
            Outcome::Closed(close_word(&reason)),
        );
        shared.wake_host();
    }
}

/// Refuses a dial to an endpoint that no machine of the roster bound, before a packet leaves.
struct RosterHook {
    desk: Arc<RosterDesk>,
    receipts: Arc<Mutex<ReceiptBook>>,
}

impl fmt::Debug for RosterHook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RosterHook")
    }
}

impl EndpointHooks for RosterHook {
    async fn before_connect<'a>(
        &'a self,
        remote: &'a EndpointAddr,
        alpn: &'a [u8],
    ) -> BeforeConnectOutcome {
        if self.desk.machine_of(&remote.id).is_some() {
            BeforeConnectOutcome::Accept
        } else {
            note(
                &self.receipts,
                Side::Dialed,
                short(&remote.id),
                None,
                alpn,
                Outcome::Refused(words::ENDPOINT_UNKNOWN.into()),
            );
            BeforeConnectOutcome::Reject
        }
    }
}

/// The replica protocol: judged in `on_accepting`, before any stream is released.
#[derive(Clone)]
struct ReplicaProtocol(Arc<Shared>);

impl fmt::Debug for ReplicaProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReplicaProtocol")
    }
}

impl ProtocolHandler for ReplicaProtocol {
    async fn on_accepting(&self, accepting: Accepting) -> Result<Connection, AcceptError> {
        let conn = accepting.await?;
        match self.0.desk.admits(&conn.remote_id(), alpn::REPLICA) {
            Ok(_) => Ok(conn),
            Err(word) => {
                self.0.refuse(Side::Accepted, &conn, &word);
                Err(AcceptError::from_err(std::io::Error::other(word)))
            }
        }
    }
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        match self.0.desk.admits(&conn.remote_id(), alpn::REPLICA) {
            Ok(machine) => self.0.install(machine, conn.clone(), Side::Accepted, None),
            Err(word) => self.0.refuse(Side::Accepted, &conn, &word),
        }
        conn.closed().await;
        Ok(())
    }
}

/// The binding's presentation: one stream of a bounded size, judged by the roster within the judge's wait.
#[derive(Clone)]
struct BindProtocol(Arc<Shared>);

impl fmt::Debug for BindProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BindProtocol")
    }
}

impl ProtocolHandler for BindProtocol {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let shared = &self.0;
        let wait = shared.config.judge_wait;
        let read = tokio::time::timeout(wait, async {
            let mut recv = conn.accept_uni().await.ok()?;
            recv.read_to_end(LARGEST_BINDING).await.ok()
        })
        .await;
        let binding = read
            .ok()
            .flatten()
            .and_then(|bytes| postcard::from_bytes::<EndpointBinding>(&bytes).ok());
        let Some(binding) = binding.filter(|b| b.endpoint == *conn.remote_id().as_bytes()) else {
            shared.refuse(Side::Accepted, &conn, words::BINDING_REFUSED);
            return Ok(());
        };
        let machine = match shared.desk.offer(&binding) {
            Ok((machine, _)) => machine,
            Err(_) => {
                shared.refuse(Side::Accepted, &conn, words::BINDING_REFUSED);
                return Ok(());
            }
        };
        shared.wake_host();
        match shared.desk.judged(machine, wait).await {
            Standing::Judged(Judgement::Admitted(_)) => {
                conn.close(VarInt::from_u32(CLOSE_ACCEPTED), b"path.binding_admitted");
            }
            Standing::Judged(Judgement::Refused(word)) => {
                shared.refuse(Side::Accepted, &conn, &word)
            }
            Standing::Revoked(_) => shared.refuse(Side::Accepted, &conn, words::MACHINE_REVOKED),
            Standing::Waiting => shared.refuse(Side::Accepted, &conn, words::AWAITING_JUDGEMENT),
        }
        Ok(())
    }
}

fn relay_mode(choice: &RelayChoice) -> Result<RelayMode, MeshFault> {
    Ok(match choice {
        RelayChoice::Disabled => RelayMode::Disabled,
        RelayChoice::Private(urls) => {
            let urls: Result<Vec<RelayUrl>, _> = urls
                .iter()
                .map(|u| {
                    u.parse::<RelayUrl>()
                        .map_err(|_| MeshFault(format!("not a relay URL: {u}")))
                })
                .collect();
            RelayMode::custom(urls?)
        }
        RelayChoice::PublicForDevelopment => RelayMode::Default,
    })
}

/// One machine's mesh. Dropping it closes the endpoint and every connection.
pub struct Mesh {
    shared: Arc<Shared>,
    router: Option<Router>,
    runtime: Option<Runtime>,
    handle: Handle,
}

impl Mesh {
    /// Binds the endpoint with this machine's transport identity and starts accepting. Nothing is dialed and nothing
    /// is admitted until the host's judge has spoken ([`Mesh::follow`]).
    pub fn start(
        identity: &TransportIdentity,
        config: MeshConfig,
        direct_paths: bool,
    ) -> Result<Mesh, MeshFault> {
        config.check().map_err(MeshFault)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("iroh-mesh")
            .enable_all()
            .build()
            .map_err(|e| MeshFault(format!("the mesh's runtime did not start: {e}")))?;
        let handle = runtime.handle().clone();
        let desk = Arc::new(RosterDesk::new());
        let receipts = Arc::new(Mutex::new(ReceiptBook::new(config.receipts_kept)));
        let lookup = MemoryLookup::new();
        let transport = QuicTransportConfig::builder()
            .stream_receive_window(VarInt::from_u32(config.stream_window))
            .receive_window(VarInt::from_u32(config.connection_window))
            .keep_alive_interval(Duration::from_secs(5))
            .build();
        let mut builder = Endpoint::builder(presets::Minimal)
            .secret_key(identity.secret_key())
            .address_lookup(lookup.clone())
            .hooks(RosterHook {
                desk: desk.clone(),
                receipts: receipts.clone(),
            })
            .transport_config(transport)
            .relay_mode(relay_mode(&config.relay)?);
        if !direct_paths {
            builder = builder.clear_ip_transports();
        } else if !config.listen.is_empty() {
            builder = builder.clear_ip_transports();
            for addr in &config.listen {
                builder = builder
                    .bind_addr(*addr)
                    .map_err(|e| MeshFault(format!("cannot bind {addr}: {e}")))?;
            }
        }
        if !config.relay_roots.is_empty() {
            let roots = config
                .relay_roots
                .iter()
                .map(|der| rustls::pki_types::CertificateDer::from(der.clone()));
            builder = builder
                .ca_tls_config(iroh_relay_tls::CaTlsConfig::embedded().with_extra_roots(roots));
        }
        let endpoint = runtime
            .block_on(builder.bind())
            .map_err(|e| MeshFault(format!("the endpoint did not bind: {e}")))?;
        let shared = Arc::new(Shared {
            me: identity.machine(),
            binding: identity.binding().clone(),
            endpoint: endpoint.clone(),
            desk,
            receipts,
            lookup,
            tickets: Mutex::new(BTreeMap::new()),
            links: Mutex::new(BTreeMap::new()),
            dialing: Mutex::new(BTreeSet::new()),
            presented: Mutex::new(BTreeSet::new()),
            inbound: Mutex::new(VecDeque::new()),
            counters: Counters::default(),
            wake: Mutex::new(None),
            bulk_hold: watch::channel(false).0,
            next_link: AtomicU64::new(1),
            new_links: Mutex::new(Vec::new()),
            stopping: std::sync::atomic::AtomicBool::new(false),
            config,
        });
        runtime.spawn(keep_connected(shared.clone()));
        let router = {
            let _inside = runtime.enter();
            Router::builder(endpoint)
                .accept(alpn::REPLICA, ReplicaProtocol(shared.clone()))
                .accept(alpn::BIND, BindProtocol(shared.clone()))
                .spawn()
        };
        Ok(Mesh {
            shared,
            router: Some(router),
            runtime: Some(runtime),
            handle,
        })
    }

    pub fn machine(&self) -> MachineId {
        self.shared.me
    }
    pub fn endpoint_id(&self) -> EndpointId {
        self.shared.endpoint.id()
    }
    /// The sockets the endpoint bound.
    pub fn bound(&self) -> Vec<SocketAddr> {
        self.shared.endpoint.bound_sockets()
    }
    /// How many address lookups the endpoint holds: one, the roster's own (no DNS, no pkarr, no DHT).
    pub fn address_lookups(&self) -> usize {
        self.shared
            .endpoint
            .address_lookup()
            .map_or(0, |services| services.len())
    }

    /// This machine's ticket as the endpoint knows its addresses now, without waiting for any.
    pub fn ticket_now(&self) -> PeerTicket {
        self.ticket_of(self.shared.endpoint.addr())
    }

    /// This machine's ticket: its binding, the direct addresses the endpoint knows (waiting a little for the first
    /// ones) and the relays it is reached through.
    pub fn ticket(&self) -> PeerTicket {
        let endpoint = self.shared.endpoint.clone();
        let addr = self.handle.block_on(async move {
            let mut watch = endpoint.watch_addr();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
            loop {
                let addr = watch.get();
                if addr.ip_addrs().next().is_some() || addr.relay_urls().next().is_some() {
                    return addr;
                }
                if tokio::time::timeout_at(deadline, watch.updated())
                    .await
                    .is_err()
                {
                    return watch.get();
                }
            }
        });
        self.ticket_of(addr)
    }

    fn ticket_of(&self, addr: EndpointAddr) -> PeerTicket {
        let mut direct: Vec<SocketAddr> = addr.ip_addrs().copied().collect();
        for bound in self.bound() {
            if !bound.ip().is_unspecified() && !direct.contains(&bound) {
                direct.push(bound);
            }
        }
        let mut relays: Vec<String> = addr.relay_urls().map(|u| u.to_string()).collect();
        if relays.is_empty()
            && let RelayChoice::Private(urls) = &self.shared.config.relay
        {
            relays = urls.clone();
        }
        PeerTicket {
            binding: self.shared.binding.clone(),
            direct,
            relays,
        }
    }

    /// Takes a peer's ticket: the machine becomes dialable and is offered to the roster's judgement. Its address
    /// enters the endpoint's one address lookup.
    pub fn add_peer(&self, ticket: PeerTicket) -> Result<MachineId, MeshFault> {
        let addr = ticket.endpoint_addr()?;
        if ticket.machine() == self.shared.me {
            return Err(MeshFault("a machine's own ticket names no peer".into()));
        }
        let (machine, _) = self
            .shared
            .desk
            .offer(&ticket.binding)
            .map_err(|f| MeshFault(f.to_string()))?;
        self.shared.lookup.set_endpoint_info(addr);
        lock(&self.shared.tickets).insert(machine, ticket);
        self.shared.wake_host();
        Ok(machine)
    }
    /// The tickets of the peers this mesh may dial.
    pub fn peer_tickets(&self) -> Vec<PeerTicket> {
        lock(&self.shared.tickets).values().cloned().collect()
    }
    /// Whether the mesh knows where to dial the machine.
    pub fn has_route(&self, machine: MachineId) -> bool {
        lock(&self.shared.tickets).contains_key(&machine) || self.is_connected(machine)
    }

    /// The host's judgement of every machine the mesh knows a binding of (the Gate's live roster and grants). A
    /// machine judged out after it was admitted is cut at once and given back.
    pub fn follow(
        &self,
        judge: &mut dyn FnMut(MachineId, &PublicKey) -> Judgement,
    ) -> Vec<MachineId> {
        let lost = self.shared.desk.follow(judge);
        for machine in &lost {
            self.shared.revoke(*machine);
        }
        lost
    }
    /// The machines a link to came up since the last call: the host meets them (a machine that dialed this one after
    /// a restart is in no list of the host's) and hands them what they are owed.
    pub fn take_new_links(&self) -> Vec<MachineId> {
        std::mem::take(&mut *lock(&self.shared.new_links))
    }
    /// Whether some machine waits for the host's judgement (the host should follow soon).
    pub fn awaits_judgement(&self) -> bool {
        self.shared.desk.any_waiting()
    }

    /// Hands frames to a machine. Refused with Replica's `PEER_UNREACHABLE` when the machine is not admitted or
    /// has no live connection (a dial starts then): nothing is sent. Interactive frames go as one block on the
    /// connection's interactive stream; each bulk frame on a stream of its own.
    pub fn send(&self, to: MachineId, frames: Vec<(Lane, Vec<u8>)>) -> Result<(), Refusal> {
        let unreachable = |why: String| Refusal::new(core_replica::words::PEER_UNREACHABLE, why);
        if let Err(word) = self.shared.desk.admits_machine(to, alpn::REPLICA) {
            if word != words::NO_ROUTE {
                let endpoint = self
                    .shared
                    .desk
                    .endpoint_of(to)
                    .map_or_else(|| "-".to_string(), |e| short(&e));
                self.shared.note(
                    Side::Dialed,
                    endpoint,
                    Some(to),
                    alpn::REPLICA,
                    Outcome::Refused(word.clone()),
                );
            }
            return Err(unreachable(format!(
                "the mesh does not admit the machine {to}: {word}"
            )));
        }
        let link = lock(&self.shared.links)
            .get(&to)
            .filter(|l| l.conn.close_reason().is_none() && !l.interactive.is_closed())
            .map(|l| (l.conn.clone(), l.interactive.clone()));
        let Some((conn, interactive)) = link else {
            self.dial(to);
            return Err(unreachable(format!(
                "the machine {to} has no live connection; it is being dialed"
            )));
        };
        let mut batch = Vec::new();
        let mut bulk = Vec::new();
        for (lane, frame) in frames {
            match lane {
                Lane::Interactive => batch.push(frame),
                Lane::Bulk => bulk.push(frame),
            }
        }
        let batch_bytes: usize = batch.iter().map(|f| f.len() + 4).sum();
        if batch_bytes > self.shared.config.largest_batch
            || batch
                .iter()
                .chain(&bulk)
                .any(|f| f.len() > self.shared.config.largest_frame)
        {
            return Err(unreachable(format!(
                "a send of {batch_bytes} bytes to the machine {to} is over the mesh's bounds of a batch or a frame"
            )));
        }
        if !batch.is_empty() {
            let count = batch.len();
            // One send is one batch: its blocks go to the stream's writer as one entry, and the peer hands the batch on
            // whole when its last block is read.
            let parts = wire::split_batch(&batch, wire::BLOCK_BUDGET);
            let mut blocks = Vec::new();
            let (mut plain, mut stored) = (0, 0);
            for (index, part) in parts.iter().enumerate() {
                let (block, block_plain) = wire::encode_block(part, index + 1 < parts.len());
                plain += block_plain;
                stored += block.len() - wire::BLOCK_HEADER;
                blocks.extend_from_slice(&block);
            }
            if interactive.send(blocks).is_err() {
                return Err(unreachable(format!(
                    "the connection to the machine {to} closed"
                )));
            }
            add(&self.shared.counters.interactive_frames_out, count);
            add(&self.shared.counters.interactive_plain_bytes_out, plain);
            add(&self.shared.counters.interactive_stored_bytes_out, stored);
        }
        for frame in bulk {
            self.handle
                .spawn(write_bulk(self.shared.clone(), conn.clone(), frame));
        }
        Ok(())
    }
    /// Dials the machine in the background, once at a time.
    pub fn dial(&self, to: MachineId) {
        let _inside = self.handle.enter();
        self.shared.start_dial(to);
    }
    /// Every frame that arrived from an admitted machine, in the order each stream gave it.
    pub fn take(&self) -> Vec<(MachineId, Vec<u8>)> {
        lock(&self.shared.inbound).drain(..).collect()
    }

    pub fn is_connected(&self, machine: MachineId) -> bool {
        lock(&self.shared.links)
            .get(&machine)
            .is_some_and(|l| l.conn.close_reason().is_none())
    }
    /// The path the machine's live connection sends on now.
    pub fn path_to(&self, machine: MachineId) -> Option<PathKind> {
        let conn = lock(&self.shared.links)
            .get(&machine)
            .map(|l| l.conn.clone())?;
        kind_of(&conn.paths())
    }
    /// Every path receipt kept, newest first.
    pub fn receipts(&self) -> Vec<PathReceipt> {
        lock(&self.shared.receipts).newest_first()
    }
    /// The number of the newest receipt.
    pub fn receipts_seq(&self) -> u64 {
        lock(&self.shared.receipts).newest_seq()
    }
    /// Takes in the receipts of an earlier mesh of this machine (newest first), behind its own, numbered on from them:
    /// the owner's history survives the machine leaving the network and coming back.
    pub fn carry_receipts(&self, earlier: Vec<PathReceipt>) {
        lock(&self.shared.receipts).carry(earlier);
    }
    pub fn counts(&self) -> MeshCounts {
        let c = &self.shared.counters;
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);
        MeshCounts {
            connections: get(&c.connections),
            accepts_refused: get(&c.accepts_refused),
            interactive_frames_out: get(&c.interactive_frames_out),
            interactive_plain_bytes_out: get(&c.interactive_plain_bytes_out),
            interactive_stored_bytes_out: get(&c.interactive_stored_bytes_out),
            interactive_frames_in: get(&c.interactive_frames_in),
            bulk_frames_out: get(&c.bulk_frames_out),
            bulk_frames_in: get(&c.bulk_frames_in),
            bulk_bytes_in: get(&c.bulk_bytes_in),
        }
    }
    /// The host's waker: called when frames arrive, a dial ends or a machine waits for judgement.
    pub fn set_wake(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        *lock(&self.shared.wake) = Some(wake);
    }
    /// Holds (or releases) the reading of bulk streams after their first piece: what a slow disk or a full buffer
    /// does to a large transfer, for proving that interactive frames do not wait behind it.
    #[doc(hidden)]
    pub fn hold_bulk_receive(&self, hold: bool) {
        self.shared.bulk_hold.send_replace(hold);
    }
    /// Stops dialing, closes every connection (each keeps its close receipt) and the endpoint. Safe to call from
    /// inside another runtime: the shutdown then runs on a thread of its own.
    pub fn close(&mut self) {
        self.shared.stopping.store(true, Ordering::Relaxed);
        let links = std::mem::take(&mut *lock(&self.shared.links));
        for (machine, link) in links {
            link.conn.close(
                VarInt::from_u32(CLOSE_STOPPING),
                words::MESH_STOPPED.as_bytes(),
            );
            let outcome = Outcome::Closed(words::MESH_STOPPED.into());
            self.shared.note(
                link.side,
                short(&link.conn.remote_id()),
                Some(machine),
                alpn::REPLICA,
                outcome,
            );
        }
        let (router, runtime, handle) =
            (self.router.take(), self.runtime.take(), self.handle.clone());
        let stop = move || {
            if let Some(router) = router {
                let _ = handle.block_on(router.shutdown());
            }
            if let Some(runtime) = runtime {
                runtime.shutdown_timeout(Duration::from_secs(2));
            }
        };
        if Handle::try_current().is_ok() {
            std::thread::scope(|scope| {
                scope.spawn(stop);
            });
        } else {
            stop();
        }
    }
}

impl Drop for Mesh {
    fn drop(&mut self) {
        self.close();
    }
}

mod iroh_relay_tls {
    pub use iroh::tls::CaTlsConfig;
}
