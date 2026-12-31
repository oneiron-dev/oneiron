//! One machine's mesh: its iroh endpoint, the peers it may dial, the live connections, what arrived, and the path
//! receipts. Synchronous at its face; the network runs on the mesh's own runtime.

use crate::config::{MeshConfig, RelayChoice};
use crate::identity::{EndpointBinding, TransportIdentity};
use crate::receipt::{Outcome, PathKind, PathReceipt, ReceiptBook, Side};
use crate::roster::{Judgement, OfferFault, RosterDesk, Standing};
use crate::ticket::{MAX_DIRECT_ADDRS, MAX_RELAYS, PeerTicket, TicketFault};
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
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMap, RelayMode, RelayUrl, TransportAddr, Watcher,
};
use n0_future::StreamExt;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::{Notify, Semaphore, mpsc, watch};

mod health;
mod hygiene;
pub use health::RelayHealth;
use hygiene::{jittered_redial_delay, sanitize_direct_addrs};

/// The largest binding a peer may present on [`alpn::BIND`].
pub const LARGEST_BINDING: usize = 4096;

/// QUIC application close codes of the mesh (the reason bytes carry the word of [`crate::words`]).
const CLOSE_ACCEPTED: u32 = 1;
const CLOSE_FRAMING: u32 = 400;
const CLOSE_REFUSED: u32 = 403;
const CLOSE_DUPLICATE: u32 = 409;
const CLOSE_REVOKED: u32 = 410;
const CLOSE_STOPPING: u32 = 0;

/// Maximum length of a remote peer's close reason stored in a receipt.
const MAX_CLOSE_WORD: usize = 64;
/// Maximum concurrent bulk unidirectional streams per connection (both inbound and outbound).
const MAX_CONCURRENT_BULK_STREAMS: u32 = 16;
/// Maximum queued outbound bulk frames per live connection before `send` applies backpressure.
const MAX_BULK_QUEUED: usize = 256;
/// Bounded interactive batch queue per live connection before `send` applies backpressure.
const INTERACTIVE_QUEUE_BATCHES: usize = 256;
/// Per link, including writes in progress. An empty lane can carry one larger batch or bulk frame.
const MAX_INTERACTIVE_OUTBOUND_BYTES: usize = 64 << 20;
const MAX_BULK_OUTBOUND_BYTES: usize = 64 << 20;
/// Maximum concurrent inbound `alpn::BIND` presentations across the endpoint.
const MAX_CONCURRENT_BINDS: usize = 32;
/// Shared by unread frames and all streams currently reading a batch or bulk frame.
const INBOUND_BACKPRESSURE_BYTES: usize = 64 << 20;
/// Per-frame inbound queue slot overhead accounted toward [`INBOUND_BACKPRESSURE_BYTES`] so empty frames cannot
/// bypass inbound backpressure.
const INBOUND_FRAME_OVERHEAD: usize = std::mem::size_of::<(MachineId, Vec<u8>)>();
/// Maximum unread inbound frames queued before stream readers pause for backpressure.
const MAX_INBOUND_FRAMES: usize = 65_536;

fn inbound_frame_cost(payload_len: usize) -> usize {
    payload_len.saturating_add(INBOUND_FRAME_OVERHEAD)
}
/// Lazy network-read growth step (prevents upfront multi-megabyte allocations from untrusted length headers).
const READ_GROW_STEP: usize = 64 << 10;
/// QUIC stream scheduling priorities: interactive frames always preempt bulk transfers under congestion.
const INTERACTIVE_PRIORITY: i32 = 10;
const BULK_PRIORITY: i32 = -10;

/// The lane a frame travels on: interactive frames keep their order on one compressed stream; a bulk frame has a
/// stream of its own, so it never stands in front of an interactive one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Interactive,
    Bulk,
}

/// Result of [`Mesh::send_bulk_keyed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkSendOutcome {
    /// Accepted onto the link's bounded bulk outbound lane with an in-flight completion guard.
    Sent,
    /// An identical bulk key is already queued or streaming on this live link; skipped without
    /// duplicating wire traffic or consuming outbound bulk budget.
    AlreadyInFlight,
}

/// Remaining bounded bulk outbound capacity on a live link to one peer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BulkOutboundRoom {
    pub available_bytes: usize,
    pub available_frames: usize,
    pub max_bytes: usize,
    pub max_frames: usize,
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

fn unreachable(why: String) -> Refusal {
    Refusal::new(core_replica::words::PEER_UNREACHABLE, why)
}

struct Link {
    id: u64,
    conn: Connection,
    outbound: Outbound,
    bulk_slots: Semaphore,
    in_flight_bulk: Arc<Mutex<HashSet<[u8; 32]>>>,
    side: Side,
}

/// A writer from a displaced link can only release its own link's key.
struct BulkKeyGuard {
    in_flight_bulk: Arc<Mutex<HashSet<[u8; 32]>>>,
    key: [u8; 32],
}

impl Drop for BulkKeyGuard {
    fn drop(&mut self) {
        lock(&self.in_flight_bulk).remove(&self.key);
    }
}

#[derive(Default)]
struct InboundQueue {
    frames: VecDeque<(MachineId, Vec<u8>)>,
    bytes: usize,
    in_flight_bytes: usize,
    /// Two unfinished batches must not each hold the room the other needs for its next block.
    multi_block_active: bool,
}

impl InboundQueue {
    fn push_batch(&mut self, machine: MachineId, frames: Vec<Vec<u8>>) {
        let added = frames.iter().fold(0usize, |acc, f| {
            acc.saturating_add(inbound_frame_cost(f.len()))
        });
        self.bytes = self.bytes.saturating_add(added);
        self.frames
            .extend(frames.into_iter().map(|frame| (machine, frame)));
    }

    fn take_all(&mut self) -> Vec<(MachineId, Vec<u8>)> {
        self.bytes = 0;
        self.frames.drain(..).collect()
    }

    fn take_up_to(&mut self, max_bytes: usize) -> Vec<(MachineId, Vec<u8>)> {
        if self.bytes <= max_bytes {
            return self.take_all();
        }
        let mut taken = Vec::new();
        let mut left = max_bytes;
        while let Some((_, frame)) = self.frames.front() {
            let cost = inbound_frame_cost(frame.len());
            if !taken.is_empty() && cost > left {
                break;
            }
            taken.push(self.frames.pop_front().unwrap());
            left = left.saturating_sub(cost);
            self.bytes = self.bytes.saturating_sub(cost);
        }
        if self.frames.is_empty() {
            self.bytes = 0;
        }
        taken
    }

    fn revoke(&mut self, machine: MachineId) {
        self.frames.retain(|(from, _)| *from != machine);
        self.bytes = self.frames.iter().fold(0usize, |acc, (_, f)| {
            acc.saturating_add(inbound_frame_cost(f.len()))
        });
    }

    fn buffered_bytes(&self) -> usize {
        self.bytes.saturating_add(self.in_flight_bytes)
    }

    fn is_backpressured(&self) -> bool {
        (!self.frames.is_empty() || self.in_flight_bytes != 0)
            && (self.buffered_bytes() >= INBOUND_BACKPRESSURE_BYTES
                || self.frames.len() >= MAX_INBOUND_FRAMES)
    }
}

/// Owns the bytes of a bulk frame or all the blocks of one interactive batch until delivery.
struct InboundReservation<'a> {
    shared: &'a Shared,
    bytes: usize,
    multi_block: bool,
}

impl<'a> InboundReservation<'a> {
    fn new(shared: &'a Shared) -> Self {
        Self {
            shared,
            bytes: 0,
            multi_block: false,
        }
    }

    async fn reserve(&mut self, closed: impl Future, bytes: usize, more: bool) -> bool {
        self.shared
            .wait_for_inbound(closed, |queue| {
                if more && !self.multi_block && queue.multi_block_active {
                    return false;
                }
                // A lone reader can grow past the watermark, even across blocks.
                let alone = queue.frames.is_empty() && queue.in_flight_bytes == self.bytes;
                if !alone
                    && (queue.frames.len() >= MAX_INBOUND_FRAMES
                        || queue.buffered_bytes().saturating_add(bytes)
                            > INBOUND_BACKPRESSURE_BYTES)
                {
                    return false;
                }
                if more {
                    queue.multi_block_active = true;
                    self.multi_block = true;
                }
                queue.in_flight_bytes += bytes;
                self.bytes += bytes;
                true
            })
            .await
    }

    fn release(&mut self, queue: &mut InboundQueue) -> bool {
        queue.in_flight_bytes -= std::mem::take(&mut self.bytes);
        let was_multi = std::mem::take(&mut self.multi_block);
        if was_multi {
            queue.multi_block_active = false;
        }
        was_multi
    }

    /// Transfer the reservation to unread frames under one lock, only while still admitted.
    fn deliver(mut self, machine: MachineId, frames: Vec<Vec<u8>>) -> bool {
        let shared = self.shared;
        let was_multi = {
            let mut inbound = lock(&shared.inbound);
            if shared.stopping.load(Ordering::Acquire)
                || shared.desk.admits_machine(machine, alpn::REPLICA).is_err()
            {
                return false;
            }
            let was_multi = self.release(&mut inbound);
            inbound.push_batch(machine, frames);
            was_multi
        };
        if was_multi {
            shared.inbound_drained.notify_waiters();
        }
        shared.wake_host();
        true
    }
}

impl Drop for InboundReservation<'_> {
    fn drop(&mut self) {
        if self.bytes != 0 || self.multi_block {
            let shared = self.shared;
            self.release(&mut lock(&shared.inbound));
            shared.inbound_drained.notify_waiters();
        }
    }
}

/// Returns `true` when an incoming live connection (`incoming_side`) loses to an existing live connection
/// (`existing_side`) for the same peer and must be closed as a duplicate. Between opposite sides, the connection
/// dialed by the lower machine id stays on both sides alike; same-side reconnects displace the older link.
fn incoming_loses_duplicate_tie(
    me: MachineId,
    peer: MachineId,
    existing_side: Side,
    incoming_side: Side,
) -> bool {
    let dialer = |s: Side| if s == Side::Dialed { me } else { peer };
    dialer(incoming_side) != dialer(existing_side) && dialer(incoming_side) > dialer(existing_side)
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
    links: Mutex<HashMap<MachineId, Arc<Link>>>,
    dialing: Mutex<BTreeSet<MachineId>>,
    /// Retry deadlines. Only failed dials increase the attempt count.
    redial: Mutex<BTreeMap<MachineId, Redial>>,
    dial_wake: Notify,
    presented: Mutex<BTreeSet<MachineId>>,
    inbound: Mutex<InboundQueue>,
    inbound_drained: Notify,
    counters: Counters,
    peer_bulk_bytes_in: Mutex<HashMap<MachineId, Arc<AtomicU64>>>,
    wake: Mutex<Option<Wake>>,
    bulk_hold: watch::Sender<bool>,
    bind_slots: Arc<Semaphore>,
    max_bulk_streams: usize,
    next_link: AtomicU64,
    /// The machines a link to came up since the host last asked ([`Mesh::take_new_links`]).
    new_links: Mutex<BTreeSet<MachineId>>,
    health: Mutex<VecDeque<RelayHealth>>,
    /// Shared with the endpoint: remove_relay and insert_relay change this map in place.
    relays: RelayMap,
    /// Set when the mesh stops: nothing is dialed or installed any more.
    stopping: AtomicBool,
    stop: watch::Sender<bool>,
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

/// Runs an async future on `handle` safely even when called from inside another Tokio runtime.
fn block_on_safe<F, R>(handle: &Handle, fut: F) -> R
where
    F: Future<Output = R> + Send,
    R: Send,
{
    if Handle::try_current().is_ok() {
        let h = handle.clone();
        std::thread::scope(|scope| {
            scope
                .spawn(move || h.block_on(fut))
                .join()
                .expect("mesh blocking call did not panic")
        })
    } else {
        handle.block_on(fut)
    }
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

fn sanitize_close_reason(reason: &[u8]) -> String {
    if !reason.is_empty()
        && reason.len() <= MAX_CLOSE_WORD
        && reason
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        String::from_utf8_lossy(reason).into_owned()
    } else {
        words::CONNECTION_ENDED.to_string()
    }
}

/// Extracts a bounded, sanitized protocol word from a remote peer's close reason; rejects control characters,
/// whitespace, or oversized untrusted strings so remote peers cannot inject arbitrary bytes into receipts.
fn close_word(reason: &ConnectionError) -> String {
    match reason {
        ConnectionError::ApplicationClosed(close) => sanitize_close_reason(&close.reason),
        _ => words::CONNECTION_ENDED.to_string(),
    }
}

struct Redial {
    at: tokio::time::Instant,
    attempt: u32,
}

impl Redial {
    fn new(me: MachineId, peer: MachineId, attempt: u32, now: tokio::time::Instant) -> Self {
        // Leave room for the full quarter-window even after a long outage.
        let base = REDIAL_FIRST
            .saturating_mul(2u32.saturating_pow(attempt.saturating_sub(1)))
            .min(REDIAL_LONGEST * 4 / 5);
        let delay = jittered_redial_delay(base, me, peer, attempt, REDIAL_LONGEST);
        // Attempt zero is a fresh start: keep only the stagger, not a failure penalty.
        let wait = if attempt == 0 { delay - base } else { delay };
        Self {
            at: now + wait,
            attempt,
        }
    }
}

/// RAII guard ensuring `dialing` is cleared even if a dial task is cancelled or panics.
struct DialGuard {
    shared: Arc<Shared>,
    to: MachineId,
}

impl Drop for DialGuard {
    fn drop(&mut self) {
        lock(&self.shared.dialing).remove(&self.to);
        self.shared.wake_host();
    }
}

/// A share of one link's count or byte budget. It moves into the writer, not just up to dequeue.
struct Queued {
    counter: Arc<AtomicUsize>,
    amount: usize,
}

impl Queued {
    fn reserve(counter: &Arc<AtomicUsize>, amount: usize, limit: usize) -> Option<Self> {
        counter
            .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |used| {
                used.checked_add(amount).filter(|&total| total <= limit)
            })
            .ok()?;
        Some(Self {
            counter: counter.clone(),
            amount,
        })
    }

    fn split(&mut self, amount: usize) -> Self {
        self.amount -= amount;
        Self {
            counter: self.counter.clone(),
            amount,
        }
    }

    fn release(&mut self) {
        let amount = std::mem::take(&mut self.amount);
        if amount != 0 {
            self.counter.fetch_sub(amount, Ordering::Relaxed);
        }
    }
}

impl Drop for Queued {
    fn drop(&mut self) {
        self.release();
    }
}

struct InteractiveBatch {
    frames: Vec<Vec<u8>>,
    _bytes: Queued,
}

struct Outbound {
    shared: Weak<Shared>,
    interactive: mpsc::Sender<InteractiveBatch>,
    interactive_bytes: Arc<AtomicUsize>,
    bulk_queued: Arc<AtomicUsize>,
    bulk_bytes: Arc<AtomicUsize>,
}

impl Outbound {
    fn new() -> (Self, mpsc::Receiver<InteractiveBatch>) {
        let (interactive, rx) = mpsc::channel(INTERACTIVE_QUEUE_BATCHES);
        let queues = Self {
            shared: Weak::new(),
            interactive,
            interactive_bytes: Arc::default(),
            bulk_queued: Arc::default(),
            bulk_bytes: Arc::default(),
        };
        (queues, rx)
    }

    fn bulk_room(&self) -> BulkOutboundRoom {
        let bytes = self.bulk_bytes.load(Ordering::Relaxed);
        let frames = self.bulk_queued.load(Ordering::Relaxed);
        BulkOutboundRoom {
            available_bytes: MAX_BULK_OUTBOUND_BYTES.saturating_sub(bytes),
            available_frames: MAX_BULK_QUEUED.saturating_sub(frames),
            max_bytes: MAX_BULK_OUTBOUND_BYTES,
            max_frames: MAX_BULK_QUEUED,
        }
    }

    fn enqueue_keyed(
        &self,
        to: MachineId,
        in_flight_bulk: &Arc<Mutex<HashSet<[u8; 32]>>>,
        key: [u8; 32],
        frame: &[Vec<u8>; 1],
    ) -> Result<Option<(BulkKeyGuard, PendingBulk)>, String> {
        if !lock(in_flight_bulk).insert(key) {
            return Ok(None);
        }
        let guard = BulkKeyGuard {
            in_flight_bulk: in_flight_bulk.clone(),
            key,
        };
        let pending = self
            .enqueue(to, Vec::new(), 0, frame)?
            .expect("one bulk frame reserves one slot");
        Ok(Some((guard, pending)))
    }

    /// Reserve both lanes first. Even a failed try_send drops both reservations.
    fn enqueue(
        &self,
        to: MachineId,
        batch: Vec<Vec<u8>>,
        plain: usize,
        bulk: &[Vec<u8>],
    ) -> Result<Option<PendingBulk>, String> {
        let pending = if bulk.is_empty() {
            None
        } else {
            let reserved = PendingBulk::reserve(self, bulk)
                .ok_or_else(|| format!("the bulk send queue to the machine {to} is full"))?;
            Some(reserved)
        };
        if !batch.is_empty() {
            let full = || format!("the interactive queue to the machine {to} is full");
            // Raising the limit to this batch's own size admits it only on an empty lane.
            let limit = MAX_INTERACTIVE_OUTBOUND_BYTES.max(plain);
            let bytes = Queued::reserve(&self.interactive_bytes, plain, limit).ok_or_else(full)?;
            let queued = InteractiveBatch {
                frames: batch,
                _bytes: bytes,
            };
            self.interactive.try_send(queued).map_err(|err| match err {
                mpsc::error::TrySendError::Full(_) => full(),
                mpsc::error::TrySendError::Closed(_) => {
                    format!("the connection to the machine {to} closed")
                }
            })?;
        }
        Ok(pending)
    }
}

/// One reservation for the entire send, split between the bulk tasks only after both lanes commit.
struct PendingBulk {
    slots: Queued,
    bytes: Queued,
    shared: Weak<Shared>,
}

impl PendingBulk {
    fn reserve(outbound: &Outbound, frames: &[Vec<u8>]) -> Option<Self> {
        let slots = Queued::reserve(&outbound.bulk_queued, frames.len(), MAX_BULK_QUEUED)?;
        let total = frames
            .iter()
            .try_fold(0usize, |n, f| n.checked_add(f.len()))?;
        // Raising the limit to this send's own size admits it only on an empty lane.
        let limit = MAX_BULK_OUTBOUND_BYTES.max(total);
        let bytes = Queued::reserve(&outbound.bulk_bytes, total, limit)?;
        Some(Self {
            slots,
            bytes,
            shared: outbound.shared.clone(),
        })
    }

    fn take_frame(&mut self, len: usize) -> Self {
        Self {
            slots: self.slots.split(1),
            bytes: self.bytes.split(len),
            shared: self.shared.clone(),
        }
    }
}

impl Drop for PendingBulk {
    fn drop(&mut self) {
        // A fully split reservation owns nothing. A zero-byte frame still owns a slot.
        if self.slots.amount == 0 {
            return;
        }
        self.bytes.release();
        self.slots.release();
        if let Some(shared) = self.shared.upgrade() {
            shared.wake_host();
        }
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
    fn is_connected(&self, machine: MachineId) -> bool {
        lock(&self.links)
            .get(&machine)
            .is_some_and(|l| l.conn.close_reason().is_none())
    }
    /// Closes a connection that is not admitted, before any stream of it is read, and keeps the refusal.
    fn refuse(&self, side: Side, conn: &Connection, word: &str) {
        let machine = self.desk.machine_of(&conn.remote_id());
        self.refuse_machine(side, conn, machine, word);
    }
    fn refuse_machine(
        &self,
        side: Side,
        conn: &Connection,
        machine: Option<MachineId>,
        word: &str,
    ) {
        conn.close(VarInt::from_u32(CLOSE_REFUSED), word.as_bytes());
        add(&self.counters.accepts_refused, 1);
        let remote = conn.remote_id();
        self.note(
            side,
            short(&remote),
            machine,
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
        if self.stopping.load(Ordering::Acquire) {
            conn.close(
                VarInt::from_u32(CLOSE_STOPPING),
                words::MESH_STOPPED.as_bytes(),
            );
            return;
        }
        if let Err(word) = self.desk.admits_machine(machine, alpn::REPLICA) {
            self.refuse_machine(side, &conn, Some(machine), &word);
            return;
        }
        let id = self.next_link.fetch_add(1, Ordering::Relaxed);
        let (mut outbound, rx) = Outbound::new();
        outbound.shared = Arc::downgrade(self);
        // Defer all `self.note(...)` calls until after `links` lock is dropped to maintain strict lock ordering.
        let displaced_note: Option<(Side, String, Outcome)>;
        {
            let mut links = lock(&self.links);
            if self.stopping.load(Ordering::Acquire) {
                drop(links);
                conn.close(
                    VarInt::from_u32(CLOSE_STOPPING),
                    words::MESH_STOPPED.as_bytes(),
                );
                return;
            }
            if let Err(word) = self.desk.admits_machine(machine, alpn::REPLICA) {
                drop(links);
                self.refuse_machine(side, &conn, Some(machine), &word);
                return;
            }
            if let Some(old) = links.get(&machine)
                && old.conn.close_reason().is_none()
            {
                if incoming_loses_duplicate_tie(self.me, machine, old.side, side) {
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
                displaced_note = Some((
                    old.side,
                    short(&old.conn.remote_id()),
                    Outcome::Closed(words::DUPLICATE_CONNECTION.into()),
                ));
            } else if let Some(old) = links.get(&machine)
                && let Some(reason) = old.conn.close_reason()
            {
                // A link that ended and whose watcher has not run yet: its close is kept here, as the watcher will
                // find this link in its place.
                displaced_note = Some((
                    old.side,
                    short(&old.conn.remote_id()),
                    Outcome::Closed(close_word(&reason)),
                ));
            } else {
                displaced_note = None;
            }
            links.insert(
                machine,
                Arc::new(Link {
                    id,
                    conn: conn.clone(),
                    outbound,
                    bulk_slots: Semaphore::new(self.max_bulk_streams),
                    in_flight_bulk: Arc::default(),
                    side,
                }),
            );
        }
        if let Some((old_side, old_endpoint, outcome)) = displaced_note {
            self.note(
                old_side,
                old_endpoint,
                Some(machine),
                alpn::REPLICA,
                outcome,
            );
        }
        lock(&self.redial).remove(&machine);
        let path = kind_of(&conn.paths()).unwrap_or(PathKind::Direct);
        add(&self.counters.connections, 1);
        lock(&self.new_links).insert(machine);
        self.note(
            side,
            short(&conn.remote_id()),
            Some(machine),
            alpn::REPLICA,
            Outcome::Connected(path),
        );
        tokio::spawn(write_interactive(self.clone(), conn.clone(), rx));
        tokio::spawn(read_streams(self.clone(), conn.clone(), machine, first));
        tokio::spawn(watch_paths(self.clone(), conn.clone(), machine, side));
        tokio::spawn(watch_close(self.clone(), conn, machine, id, side));
        self.wake_host();
    }
    /// Pauses stream readers when unread inbound bytes reach [`INBOUND_BACKPRESSURE_BYTES`] or queued frames reach
    /// [`MAX_INBOUND_FRAMES`] so QUIC flow control slows the peer instead of exhausting RAM. Returns `false` if
    /// `conn` closed while waiting.
    async fn wait_inbound_room(&self, conn: &Connection) -> bool {
        self.wait_inbound_room_until(async {
            let _ = conn.closed().await;
        })
        .await
    }
    async fn wait_inbound_room_until<F: Future<Output = ()>>(&self, closed: F) -> bool {
        self.wait_for_inbound(closed, |queue| !queue.is_backpressured())
            .await
    }
    async fn wait_for_inbound(
        &self,
        closed: impl Future,
        mut ready: impl FnMut(&mut InboundQueue) -> bool,
    ) -> bool {
        tokio::pin!(closed);
        loop {
            let notified = self.inbound_drained.notified();
            tokio::pin!(notified);
            // Register in the waitlist before inspecting `inbound` so a concurrent `take()` cannot lose our wakeup.
            notified.as_mut().enable();
            if ready(&mut lock(&self.inbound)) {
                return true;
            }
            tokio::select! {
                _ = &mut closed => return false,
                _ = notified => {}
            }
        }
    }
    /// Cuts a machine that fell out of the roster: its connection closed with the revocation's word (every stream
    /// with it, a bulk write blocked on it too), what it handed and was not taken yet dropped.
    fn revoke(&self, machine: MachineId) {
        let link = lock(&self.links).remove(&machine);
        lock(&self.new_links).remove(&machine);
        lock(&self.redial).remove(&machine);
        {
            let mut inbound = lock(&self.inbound);
            inbound.revoke(machine);
        }
        self.inbound_drained.notify_waiters();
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
    fn note_dial_failed(&self, to: MachineId) {
        let mut redial = lock(&self.redial);
        let attempt = redial.get(&to).map_or(1, |r| r.attempt.saturating_add(1));
        let now = tokio::time::Instant::now();
        redial.insert(to, Redial::new(self.me, to, attempt, now));
    }
    /// Discard every stale deadline and streak, spreading pending retries over 0..=62.5 ms.
    fn reset_redial(&self) {
        let now = tokio::time::Instant::now();
        for (&to, retry) in lock(&self.redial).iter_mut() {
            *retry = Redial::new(self.me, to, 0, now);
        }
    }
    /// Dials the machine in the background, once at a time (if its redial backoff has elapsed).
    fn start_dial_if_due(self: &Arc<Self>, handle: &Handle, to: MachineId) {
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        let _inside = handle.enter();
        let now = tokio::time::Instant::now();
        if lock(&self.redial).get(&to).is_some_and(|r| now < r.at) {
            return;
        }
        self.start_dial(to);
    }
    /// Dials the machine in the background, once at a time. Fails closed unless the roster admits `to`.
    fn start_dial(self: &Arc<Self>, to: MachineId) {
        if self.stopping.load(Ordering::Acquire)
            || self.desk.admits_machine(to, alpn::REPLICA).is_err()
            || !lock(&self.dialing).insert(to)
        {
            return;
        }
        let shared = self.clone();
        tokio::spawn(async move {
            let _guard = DialGuard {
                shared: shared.clone(),
                to,
            };
            shared.dial(to).await;
            if !shared.stopping.load(Ordering::Acquire) && !shared.is_connected(to) {
                shared.note_dial_failed(to);
            }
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
        send.write_chunk(bytes.into())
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
    /// Keep direct addresses, but use only the operator's active private origins. Iroh races
    /// the available paths on a fresh connection, under the one dial deadline.
    fn active_addr(&self, mut addr: EndpointAddr) -> EndpointAddr {
        match &self.config.relay {
            RelayChoice::Private(_) => {
                addr.addrs.retain(|a| !a.is_relay());
                let active = self.relays.urls::<Vec<_>>();
                addr.addrs
                    .extend(active.into_iter().map(TransportAddr::Relay));
            }
            _ => addr.addrs.retain(|a| match a {
                TransportAddr::Relay(url) => self.relays.contains(url),
                _ => true,
            }),
        }
        addr
    }
    /// Dials a machine: presents the binding once, then opens the replica protocol and waits for the peer's first
    /// stream, the sign that its `on_accepting` admitted this machine (a refused dial ends in the peer's word).
    async fn dial(self: &Arc<Self>, to: MachineId) {
        if self.stopping.load(Ordering::Acquire)
            || self.is_connected(to)
            || self.desk.admits_machine(to, alpn::REPLICA).is_err()
        {
            return;
        }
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
        let addr = self.active_addr(addr);
        let endpoint = short(&addr.id);
        let deadline = tokio::time::Instant::now() + self.config.dial_wait;
        if !lock(&self.presented).contains(&to) {
            match tokio::time::timeout_at(deadline, self.present_binding(addr.clone())).await {
                Ok(Ok(())) => {
                    lock(&self.presented).insert(to);
                }
                Ok(Err(word)) => {
                    if self.desk.admits_machine(to, alpn::REPLICA).is_err() {
                        return;
                    }
                    return self.note(
                        Side::Dialed,
                        endpoint,
                        Some(to),
                        alpn::BIND,
                        Outcome::Refused(word),
                    );
                }
                Err(_) => {
                    if self.desk.admits_machine(to, alpn::REPLICA).is_err() {
                        return;
                    }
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
        if self.stopping.load(Ordering::Acquire)
            || self.is_connected(to)
            || self.desk.admits_machine(to, alpn::REPLICA).is_err()
        {
            return;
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
                if word != words::DUPLICATE_CONNECTION {
                    lock(&self.presented).remove(&to);
                }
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
/// Upper sleep cap in `keep_connected` so newly admitted ticketed peers are noticed promptly.
const KEEP_CONNECTED_POLL: Duration = Duration::from_millis(100);

/// Keeps every admitted machine with a ticket connected, whether or not the host has frames for it now: a joining
/// copy holds nothing to send before the vault's log arrives, and the machine that has the log may hold no ticket of
/// it. One dial at a time a machine; after a dial finishes without connecting, the wait doubles with 0–25% jitter up
/// to [`REDIAL_LONGEST`]. Exits promptly when [`Mesh::close`] signals shutdown.
async fn keep_connected(shared: Arc<Shared>) {
    let mut stop = shared.stop.subscribe();
    while !*stop.borrow_and_update() {
        let now = tokio::time::Instant::now();
        let ticketed: Vec<MachineId> = lock(&shared.tickets).keys().copied().collect();
        lock(&shared.redial).retain(|machine, _| ticketed.contains(machine));
        let mut next_due = now + KEEP_CONNECTED_POLL;
        for machine in ticketed {
            if shared.is_connected(machine) {
                lock(&shared.redial).remove(&machine);
                continue;
            }
            if shared.desk.admits_machine(machine, alpn::REPLICA).is_err()
                || lock(&shared.dialing).contains(&machine)
            {
                continue;
            }
            let due = lock(&shared.redial).get(&machine).map(|r| r.at);
            if let Some(at) = due
                && now < at
            {
                if at < next_due {
                    next_due = at;
                }
                continue;
            }
            shared.start_dial(machine);
        }
        tokio::select! {
            _ = stop.changed() => break,
            _ = shared.dial_wake.notified() => {}
            _ = tokio::time::sleep_until(next_due) => {}
        }
    }
}

async fn write_interactive(
    shared: Arc<Shared>,
    conn: Connection,
    mut batches: mpsc::Receiver<InteractiveBatch>,
) {
    let Ok(mut send) = conn.open_uni().await else {
        return;
    };
    let _ = send.set_priority(INTERACTIVE_PRIORITY);
    if send.write_all(&[wire::LANE_INTERACTIVE]).await.is_err() {
        return;
    }
    let mut encoder = wire::BlockEncoder::new();
    let block_budget = wire::BLOCK_BUDGET.min(shared.config.largest_frame.max(1));
    loop {
        let batch = tokio::select! {
            _ = conn.closed() => return,
            batch = batches.recv() => match batch {
                Some(batch) => batch,
                None => break,
            },
        };
        let parts = wire::split_batch(&batch.frames, block_budget);
        for (index, part) in parts.iter().enumerate() {
            let (encoded, plain_len, stored_len) = encoder.encode(part, index + 1 < parts.len());
            add(&shared.counters.interactive_plain_bytes_out, plain_len);
            add(&shared.counters.interactive_stored_bytes_out, stored_len);
            let write = match encoded {
                wire::EncodedBlock::Plain(buf) => send.write_chunk(buf.into()).await,
                wire::EncodedBlock::Compressed(header, stored) => {
                    let mut chunks = [header.to_vec().into(), stored.into()];
                    send.write_all_chunks(&mut chunks).await
                }
            };
            if write.is_err() {
                return;
            }
        }
    }
    let _ = send.finish();
}

async fn write_bulk(
    shared: Arc<Shared>,
    link: Arc<Link>,
    _queued: PendingBulk,
    // Parameters drop in reverse order: clear the key before returning room and waking the host.
    _key: Option<BulkKeyGuard>,
    frame: Vec<u8>,
) {
    let conn = &link.conn;
    let _permit = tokio::select! {
        _ = conn.closed() => return,
        permit = link.bulk_slots.acquire() => match permit {
            Ok(permit) => permit,
            Err(_) => return,
        },
    };
    let Ok(mut send) = conn.open_uni().await else {
        return;
    };
    let _ = send.set_priority(BULK_PRIORITY);
    let mut head = [0u8; 9];
    head[0] = wire::LANE_BULK;
    head[1..9].copy_from_slice(&(frame.len() as u64).to_be_bytes());
    let mut chunks = [head.to_vec().into(), frame.into()];
    if send.write_all_chunks(&mut chunks).await.is_err() {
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
    let interactive_seen = Arc::new(AtomicBool::new(false));
    let bulk_in_slots = Arc::new(Semaphore::new(shared.max_bulk_streams));
    if let Some(first) = first {
        tokio::spawn(read_stream(
            shared.clone(),
            conn.clone(),
            machine,
            first,
            interactive_seen.clone(),
            bulk_in_slots.clone(),
        ));
    }
    while let Ok(recv) = conn.accept_uni().await {
        tokio::spawn(read_stream(
            shared.clone(),
            conn.clone(),
            machine,
            recv,
            interactive_seen.clone(),
            bulk_in_slots.clone(),
        ));
    }
}

fn framing_broken(conn: &Connection) {
    conn.close(
        VarInt::from_u32(CLOSE_FRAMING),
        words::FRAMING_BROKEN.as_bytes(),
    );
}

/// Reads exactly `len` bytes into `buf`, growing lazily in [`READ_GROW_STEP`] increments so an untrusted length
/// header cannot trigger an upfront multi-megabyte allocation before bytes actually arrive over QUIC.
async fn read_exact_bounded(recv: &mut RecvStream, len: usize, buf: &mut Vec<u8>) -> bool {
    buf.clear();
    let mut filled = 0usize;
    while filled < len {
        let step = (len - filled).min(READ_GROW_STEP);
        if buf.len() < filled + step {
            buf.resize(filled + step, 0);
        }
        match recv.read(&mut buf[filled..filled + step]).await {
            Ok(Some(0)) => return false,
            Ok(Some(n)) => filled += n,
            _ => return false,
        }
    }
    buf.truncate(len);
    true
}

async fn read_interactive(
    shared: &Shared,
    conn: &Connection,
    machine: MachineId,
    mut recv: RecvStream,
) {
    let largest_frame = shared.config.largest_frame;
    let largest_block = largest_frame.saturating_add(4);
    let mut decoder = wire::BlockDecoder::new();
    let mut stored_buf = Vec::new();
    let mut batch = Vec::new();
    let mut reservation = InboundReservation::new(shared);
    loop {
        let mut header = [0u8; wire::BLOCK_HEADER];
        if recv.read_exact(&mut header).await.is_err() {
            return;
        }
        let Some((codec, more, stored, plain)) = wire::read_header(&header, largest_block) else {
            return framing_broken(conn);
        };
        let Some(batch_bytes) = reservation.bytes.checked_add(plain) else {
            return framing_broken(conn);
        };
        // With equal frame and batch limits only a lone frame's length prefix may cross the limit.
        let needs_prefix = batch_bytes > shared.config.largest_batch;
        if needs_prefix && (more || !batch.is_empty()) {
            return framing_broken(conn);
        }
        if !reservation.reserve(conn.closed(), plain, more).await
            || !read_exact_bounded(&mut recv, stored, &mut stored_buf).await
        {
            return;
        }
        let Some(frames) = decoder.decode(codec, &stored_buf, plain, largest_frame) else {
            return framing_broken(conn);
        };
        if stored_buf.capacity() > wire::SCRATCH_RETAIN_MAX {
            stored_buf.clear();
            stored_buf.shrink_to(wire::SCRATCH_RETAIN_MAX);
        }
        if (needs_prefix && frames.len() != 1)
            || batch.len().saturating_add(frames.len()) > wire::MAX_FRAMES_PER_BATCH
        {
            return framing_broken(conn);
        }
        batch.extend(frames);
        if !more {
            let count = batch.len();
            if reservation.deliver(machine, std::mem::take(&mut batch)) {
                add(&shared.counters.interactive_frames_in, count);
            }
            reservation = InboundReservation::new(shared);
        }
    }
}

async fn read_stream(
    shared: Arc<Shared>,
    conn: Connection,
    machine: MachineId,
    mut recv: RecvStream,
    interactive_seen: Arc<AtomicBool>,
    bulk_in_slots: Arc<Semaphore>,
) {
    let largest_frame = shared.config.largest_frame;
    let mut lane = [0u8; 1];
    if recv.read_exact(&mut lane).await.is_err() {
        return;
    }
    match lane[0] {
        wire::LANE_INTERACTIVE => {
            if interactive_seen.swap(true, Ordering::AcqRel) {
                return framing_broken(&conn);
            }
            read_interactive(&shared, &conn, machine, recv).await;
        }
        wire::LANE_BULK => {
            let _permit = tokio::select! {
                _ = conn.closed() => return,
                permit = bulk_in_slots.acquire_owned() => match permit {
                    Ok(permit) => permit,
                    Err(_) => return,
                },
            };
            if !shared.wait_inbound_room(&conn).await {
                return;
            }
            let mut length = [0u8; 8];
            if recv.read_exact(&mut length).await.is_err() {
                return;
            }
            let length = u64::from_be_bytes(length);
            if length > largest_frame as u64 {
                return framing_broken(&conn);
            }
            let length = length as usize;
            let mut reservation = InboundReservation::new(&shared);
            if !reservation
                .reserve(conn.closed(), inbound_frame_cost(length), false)
                .await
            {
                return;
            }
            let peer_bytes = lock(&shared.peer_bulk_bytes_in)
                .entry(machine)
                .or_default()
                .clone();
            let mut frame = Vec::new();
            let mut filled = 0usize;
            let mut hold = shared.bulk_hold.subscribe();
            while filled < length {
                let step = (length - filled).min(READ_GROW_STEP);
                if frame.len() < filled + step {
                    frame.resize(filled + step, 0);
                }
                match recv.read(&mut frame[filled..filled + step]).await {
                    Ok(Some(0)) => return,
                    Ok(Some(n)) => {
                        filled += n;
                        add(&shared.counters.bulk_bytes_in, n);
                        add(&peer_bytes, n);
                    }
                    // A frame cut short is never handed on: no partial object is taken in.
                    _ => return,
                }
                while *hold.borrow_and_update() {
                    tokio::select! {
                        _ = conn.closed() => return,
                        changed = hold.changed() => {
                            if changed.is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            frame.truncate(length);
            if reservation.deliver(machine, vec![frame]) {
                add(&shared.counters.bulk_frames_in, 1);
            }
        }
        _ => framing_broken(&conn),
    }
}

/// Keeps a receipt of every change of the selected path, from the connection's own events (a snapshot after a lag).
async fn watch_paths(shared: Arc<Shared>, conn: Connection, machine: MachineId, side: Side) {
    let mut events = conn.path_events();
    let mut selected = conn
        .paths()
        .iter()
        .find(|p| p.is_selected())
        .map(|p| p.id());
    loop {
        let event = tokio::select! {
            _ = conn.closed() => break,
            ev = events.next() => match ev {
                Some(ev) => ev,
                None => break,
            },
        };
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
                let paths = conn.paths();
                let now_selected = paths.iter().find(|p| p.is_selected()).map(|p| p.id());
                if now_selected == selected {
                    continue;
                }
                selected = now_selected;
                match kind_of(&paths) {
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
        let now = tokio::time::Instant::now();
        lock(&shared.redial).insert(machine, Redial::new(shared.me, machine, 0, now));
        shared.dial_wake.notify_one();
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
        match self.desk.allows_dial(&remote.id, alpn) {
            Ok(_) => BeforeConnectOutcome::Accept,
            Err((machine, word)) => {
                note(
                    &self.receipts,
                    Side::Dialed,
                    short(&remote.id),
                    machine,
                    alpn,
                    Outcome::Refused(word),
                );
                BeforeConnectOutcome::Reject
            }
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
        if self.0.stopping.load(Ordering::Acquire) {
            conn.close(
                VarInt::from_u32(CLOSE_STOPPING),
                words::MESH_STOPPED.as_bytes(),
            );
            return Err(AcceptError::from_err(std::io::Error::other(
                words::MESH_STOPPED,
            )));
        }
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

/// The binding's presentation: one stream of a bounded size, bounded concurrency, and one shared deadline across
/// stream reading and roster judgement.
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
        if shared.stopping.load(Ordering::Acquire) {
            conn.close(
                VarInt::from_u32(CLOSE_STOPPING),
                words::MESH_STOPPED.as_bytes(),
            );
            return Ok(());
        }
        let Ok(_permit) = shared.bind_slots.clone().try_acquire_owned() else {
            shared.refuse(Side::Accepted, &conn, words::AWAITING_JUDGEMENT);
            return Ok(());
        };
        let deadline = tokio::time::Instant::now() + shared.config.judge_wait;
        let read = tokio::time::timeout_at(deadline, async {
            let mut recv = conn.accept_uni().await.ok()?;
            recv.read_to_end(LARGEST_BINDING).await.ok()
        })
        .await;
        let binding = read.ok().flatten().and_then(|bytes| {
            let (binding, rest) = postcard::take_from_bytes::<EndpointBinding>(&bytes).ok()?;
            rest.is_empty().then_some(binding)
        });
        let Some(binding) = binding.filter(|b| b.endpoint == *conn.remote_id().as_bytes()) else {
            shared.refuse(Side::Accepted, &conn, words::BINDING_REFUSED);
            return Ok(());
        };
        let machine = match shared.desk.offer(&binding, false) {
            Ok((machine, _)) => machine,
            Err(OfferFault::DeskFull) => {
                shared.refuse(Side::Accepted, &conn, words::AWAITING_JUDGEMENT);
                return Ok(());
            }
            Err(OfferFault::Binding(_)) => {
                shared.refuse(Side::Accepted, &conn, words::BINDING_REFUSED);
                return Ok(());
            }
        };
        shared.wake_host();
        match shared.desk.judged_until(machine, deadline).await {
            Standing::Judged(Judgement::Admitted(_)) => {
                conn.close(VarInt::from_u32(CLOSE_ACCEPTED), b"path.binding_admitted");
            }
            Standing::Judged(Judgement::Refused(word)) => {
                shared.refuse_machine(Side::Accepted, &conn, Some(machine), &word)
            }
            Standing::Revoked(_) => {
                shared.refuse_machine(Side::Accepted, &conn, Some(machine), words::MACHINE_REVOKED)
            }
            Standing::Waiting => shared.refuse_machine(
                Side::Accepted,
                &conn,
                Some(machine),
                words::AWAITING_JUDGEMENT,
            ),
        }
        Ok(())
    }
}

pub(crate) fn relay_mode(choice: &RelayChoice) -> Result<RelayMode, MeshFault> {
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
            let private = RelayMode::custom(urls?);
            match health::token()? {
                Some(token) => RelayMode::Custom(private.relay_map().with_auth_token(token)),
                None => private,
            }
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
        Self::start_with_join(identity, config, direct_paths, None)
    }

    /// Only a host with a live, single-threaded pairing judge registers JOIN.
    pub fn start_with_join(
        identity: &TransportIdentity,
        config: MeshConfig,
        direct_paths: bool,
        join: Option<crate::join::Listener>,
    ) -> Result<Mesh, MeshFault> {
        config.check().map_err(MeshFault)?;
        if !direct_paths && config.relay == RelayChoice::Disabled {
            return Err(MeshFault("relay-only requires at least one relay".into()));
        }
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
        // Bound concurrent bulk streams so that even if every bulk stream stalls and fills its full stream window,
        // the connection receive window still keeps room for the interactive stream.
        let max_bulk_streams = (config.connection_window / config.stream_window)
            .saturating_sub(1)
            .clamp(1, MAX_CONCURRENT_BULK_STREAMS);
        let max_uni_streams = 1 + max_bulk_streams;
        let transport = QuicTransportConfig::builder()
            .stream_receive_window(VarInt::from_u32(config.stream_window))
            .receive_window(VarInt::from_u32(config.connection_window))
            .send_window(u64::from(config.connection_window))
            .max_concurrent_uni_streams(VarInt::from_u32(max_uni_streams))
            .max_concurrent_bidi_streams(VarInt::from_u32(u32::from(join.is_some())))
            .datagram_receive_buffer_size(None)
            .keep_alive_interval(Duration::from_secs(5));
        // A peer's relay can die while our own home stays connected. With a spare
        // relay, expire a silent connection after two missed keepalives so it
        // cannot keep queuing traffic on the old path as the peer changes home.
        let transport = if matches!(&config.relay, RelayChoice::Private(urls) if urls.len() > 1) {
            transport.max_idle_timeout(Some(VarInt::from_u32(10_000).into()))
        } else {
            transport
        }
        .build();
        let mode = relay_mode(&config.relay)?;
        let relays = mode.relay_map();
        let mut builder = Endpoint::builder(presets::Minimal)
            .secret_key(identity.secret_key())
            .address_lookup(lookup.clone())
            .hooks(RosterHook {
                desk: desk.clone(),
                receipts: receipts.clone(),
            })
            .transport_config(transport)
            .relay_mode(mode);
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
        let endpoint = block_on_safe(&handle, builder.bind())
            .map_err(|e| MeshFault(format!("the endpoint did not bind: {e}")))?;
        let shared = Arc::new(Shared {
            me: identity.machine(),
            binding: identity.binding().clone(),
            endpoint: endpoint.clone(),
            desk,
            receipts,
            lookup,
            tickets: Mutex::new(BTreeMap::new()),
            links: Mutex::new(HashMap::new()),
            dialing: Mutex::new(BTreeSet::new()),
            redial: Mutex::new(BTreeMap::new()),
            dial_wake: Notify::new(),
            presented: Mutex::new(BTreeSet::new()),
            inbound: Mutex::new(InboundQueue::default()),
            inbound_drained: Notify::new(),
            counters: Counters::default(),
            peer_bulk_bytes_in: Mutex::new(HashMap::new()),
            wake: Mutex::new(None),
            bulk_hold: watch::channel(false).0,
            bind_slots: Arc::new(Semaphore::new(MAX_CONCURRENT_BINDS)),
            max_bulk_streams: max_bulk_streams as usize,
            next_link: AtomicU64::new(1),
            new_links: Mutex::new(BTreeSet::new()),
            health: Mutex::new(VecDeque::new()),
            relays,
            stopping: AtomicBool::new(false),
            stop: watch::channel(false).0,
            config,
        });
        runtime.spawn(health::watch_home(shared.clone()));
        runtime.spawn(keep_connected(shared.clone()));
        let router = {
            let _inside = runtime.enter();
            let mut router = Router::builder(endpoint)
                .accept(alpn::REPLICA, ReplicaProtocol(shared.clone()))
                .accept(alpn::BIND, BindProtocol(shared.clone()));
            if let Some(listener) = join {
                router = router.accept(
                    alpn::JOIN,
                    crate::join::Handler(listener, shared.receipts.clone()),
                );
            }
            router.spawn()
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
    /// ones) and the relays it is reached through. Safe to call from inside another runtime.
    pub fn ticket(&self) -> PeerTicket {
        let endpoint = self.shared.endpoint.clone();
        let addr = block_on_safe(&self.handle, async move {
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
        let mut direct: Vec<SocketAddr> = addr
            .ip_addrs()
            .copied()
            .filter(|a| !a.ip().is_unspecified() && a.port() != 0)
            .collect();
        for bound in self.bound() {
            if !bound.ip().is_unspecified() && bound.port() != 0 && !direct.contains(&bound) {
                direct.push(bound);
            }
        }
        direct.truncate(MAX_DIRECT_ADDRS);
        // Advertise candidates, not a promise that all are online. A copied ticket
        // must remain usable when the preferred home changes.
        let mut relays = match &self.shared.config.relay {
            RelayChoice::Private(urls) => urls.clone(),
            _ => addr.relay_urls().map(|u| u.to_string()).collect(),
        };
        relays.truncate(MAX_RELAYS);
        PeerTicket {
            binding: self.shared.binding.clone(),
            direct,
            relays,
        }
    }

    /// Takes a peer's ticket: the machine becomes dialable and is offered to the roster's judgement. Its address
    /// enters the endpoint's one address lookup and any previous redial backoff is cleared.
    pub fn add_peer(&self, mut ticket: PeerTicket) -> Result<MachineId, MeshFault> {
        // Validate the original binding and address bounds before replacing any unsigned hints.
        let mut addr = ticket.endpoint_addr()?;
        // Select in ticket order, not EndpointAddr's sorted order. Install exactly the
        // same candidates in MemoryLookup and in the ticket used for fresh dials.
        ticket.direct = sanitize_direct_addrs(ticket.direct);
        addr.addrs.retain(|a| match a {
            TransportAddr::Ip(ip) => ticket.direct.contains(ip),
            _ => true,
        });
        // Keep all configured candidates in the ticket, even during a temporary quarantine.
        match &self.shared.config.relay {
            RelayChoice::Disabled => ticket.relays.clear(),
            RelayChoice::Private(urls) => ticket.relays.clone_from(urls),
            RelayChoice::PublicForDevelopment => ticket.relays.retain(|s| {
                s.parse::<RelayUrl>()
                    .is_ok_and(|url| self.shared.relays.contains(&url))
            }),
        }
        if ticket.machine() == self.shared.me {
            return Err(MeshFault("a machine's own ticket names no peer".into()));
        }
        let (machine, _) = self
            .shared
            .desk
            .offer(&ticket.binding, true)
            .map_err(|f| match f {
                OfferFault::Binding(fault) => MeshFault(fault.to_string()),
                OfferFault::DeskFull => MeshFault("roster desk is full".into()),
            })?;
        {
            let mut tickets = lock(&self.shared.tickets);
            self.shared
                .lookup
                .set_endpoint_info(self.shared.active_addr(addr));
            tickets.insert(machine, ticket);
        }
        lock(&self.shared.redial).remove(&machine);
        self.shared.dial_wake.notify_one();
        self.shared.wake_host();
        Ok(machine)
    }
    /// The tickets of the peers this mesh may dial.
    pub fn peer_tickets(&self) -> Vec<PeerTicket> {
        lock(&self.shared.tickets).values().cloned().collect()
    }
    /// How many direct candidates are installed in the roster lookup for this peer.
    pub fn direct_route_count(&self, machine: MachineId) -> usize {
        self.shared
            .desk
            .endpoint_of(machine)
            .and_then(|id| self.shared.lookup.get_endpoint_info(id))
            .map_or(0, |info| info.into_endpoint_addr().ip_addrs().count())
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
        let had_waiting = self.shared.desk.any_waiting();
        let lost = self.shared.desk.follow(judge);
        for machine in &lost {
            self.shared.revoke(*machine);
        }
        if had_waiting {
            self.shared.dial_wake.notify_one();
        }
        lost
    }
    /// The machines a link to came up since the last call: the host meets them (a machine that dialed this one after
    /// a restart is in no list of the host's) and hands them what they are owed. Revoked machines are never returned.
    pub fn take_new_links(&self) -> Vec<MachineId> {
        let pending = std::mem::take(&mut *lock(&self.shared.new_links));
        pending
            .into_iter()
            .filter(|m| self.shared.desk.admits_machine(*m, alpn::REPLICA).is_ok())
            .collect()
    }
    /// Whether some machine waits for the host's judgement (the host should follow soon).
    pub fn awaits_judgement(&self) -> bool {
        self.shared.desk.any_waiting()
    }

    fn not_admitted(&self, to: MachineId, word: String) -> Refusal {
        let why = format!("the mesh does not admit the machine {to}: {word}");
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
                Outcome::Refused(word),
            );
        }
        unreachable(why)
    }

    fn live_link(&self, to: MachineId) -> Option<Arc<Link>> {
        lock(&self.shared.links)
            .get(&to)
            .filter(|l| l.conn.close_reason().is_none() && !l.outbound.interactive.is_closed())
            .cloned()
    }

    fn link_for_send(&self, to: MachineId) -> Result<Arc<Link>, Refusal> {
        self.live_link(to).ok_or_else(|| {
            self.shared.start_dial_if_due(&self.handle, to);
            unreachable(format!(
                "the machine {to} has no live connection; it is being dialed"
            ))
        })
    }

    /// Hands frames to a machine without blocking on compression or network I/O. Refused with Replica's
    /// `PEER_UNREACHABLE` when the machine is not admitted, has no live connection (a dial starts then), exceeds
    /// frame/batch bounds, or its outbound queue is full: nothing is sent. Interactive frames are compressed and
    /// written on the connection's interactive stream; each bulk frame on a low-priority stream of its own.
    pub fn send(&self, to: MachineId, frames: Vec<(Lane, Vec<u8>)>) -> Result<(), Refusal> {
        if let Err(word) = self.shared.desk.admits_machine(to, alpn::REPLICA) {
            return Err(self.not_admitted(to, word));
        }
        let link = self.link_for_send(to)?;
        let mut batch = Vec::new();
        let mut bulk = Vec::new();
        for (lane, frame) in frames {
            match lane {
                Lane::Interactive => batch.push(frame),
                Lane::Bulk => bulk.push(frame),
            }
        }
        let batch_bytes = batch
            .iter()
            .try_fold(0usize, |acc, f| acc.checked_add(f.len().checked_add(4)?));
        let count = batch.len();
        let Some(plain) = batch_bytes.filter(|&bytes| {
            (count == 1 || bytes <= self.shared.config.largest_batch)
                && count <= wire::MAX_FRAMES_PER_BATCH
                && batch
                    .iter()
                    .chain(&bulk)
                    .all(|f| f.len() <= self.shared.config.largest_frame)
        }) else {
            let shown = batch_bytes.unwrap_or(usize::MAX);
            return Err(unreachable(format!(
                "a send of {shown} bytes to the machine {to} is over the mesh's bounds of a batch or a frame"
            )));
        };
        let pending = link
            .outbound
            .enqueue(to, batch, plain, &bulk)
            .map_err(unreachable)?;
        if count != 0 {
            add(&self.shared.counters.interactive_frames_out, count);
        }
        if let Some(mut pending) = pending {
            for frame in bulk {
                let guard = pending.take_frame(frame.len());
                self.handle.spawn(write_bulk(
                    self.shared.clone(),
                    link.clone(),
                    guard,
                    None,
                    frame,
                ));
            }
        }
        Ok(())
    }

    /// Sends a single bulk frame unless this link already has a writer for `key`.
    /// The key covers both time in the queue and the write, not a peer acknowledgement.
    pub fn send_bulk_keyed(
        &self,
        to: MachineId,
        key: [u8; 32],
        frame: Vec<u8>,
    ) -> Result<BulkSendOutcome, Refusal> {
        if let Err(word) = self.shared.desk.admits_machine(to, alpn::REPLICA) {
            return Err(self.not_admitted(to, word));
        }
        let link = self.link_for_send(to)?;
        if frame.len() > self.shared.config.largest_frame {
            return Err(unreachable(format!(
                "a bulk frame of {} bytes to the machine {to} is over the mesh's frame bound",
                frame.len()
            )));
        }
        let Some((guard, pending)) = link
            .outbound
            .enqueue_keyed(to, &link.in_flight_bulk, key, std::array::from_ref(&frame))
            .map_err(unreachable)?
        else {
            return Ok(BulkSendOutcome::AlreadyInFlight);
        };
        self.handle.spawn(write_bulk(
            self.shared.clone(),
            link,
            pending,
            Some(guard),
            frame,
        ));
        Ok(BulkSendOutcome::Sent)
    }

    /// Whether `key` is queued or streaming on the admitted live link to `to`.
    pub fn is_bulk_in_flight(&self, to: MachineId, key: [u8; 32]) -> bool {
        self.shared.desk.admits_machine(to, alpn::REPLICA).is_ok()
            && self
                .live_link(to)
                .is_some_and(|link| lock(&link.in_flight_bulk).contains(&key))
    }

    /// Sample the link's bulk budget before preparing a frame. This does not reserve room or dial.
    pub fn bulk_outbound_room(&self, to: MachineId) -> Option<BulkOutboundRoom> {
        self.shared.desk.admits_machine(to, alpn::REPLICA).ok()?;
        Some(self.live_link(to)?.outbound.bulk_room())
    }

    /// Dials the machine in the background, once at a time (immediately, clearing any backoff).
    /// Fails closed without dialing unless the roster admits `to` for the replica protocol.
    pub fn dial(&self, to: MachineId) {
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
                    Outcome::Refused(word),
                );
            }
            return;
        }
        lock(&self.shared.redial).remove(&to);
        let _inside = self.handle.enter();
        self.shared.start_dial(to);
    }
    /// Every frame that arrived from an admitted machine, in the order each stream gave it.
    pub fn take(&self) -> Vec<(MachineId, Vec<u8>)> {
        self.take_up_to(usize::MAX)
    }

    /// Drain complete frames in arrival order, counting payload and queue slot bytes. A nonempty
    /// queue always yields at least one frame, even if it alone exceeds `max_bytes`.
    pub fn take_up_to(&self, max_bytes: usize) -> Vec<(MachineId, Vec<u8>)> {
        let mut inbound = lock(&self.shared.inbound);
        let taken = inbound.take_up_to(max_bytes);
        if !taken.is_empty() && !inbound.is_backpressured() {
            drop(inbound);
            self.shared.inbound_drained.notify_waiters();
        }
        taken
    }

    /// Bytes still to be taken, including queue slots but not reads in progress.
    pub fn inbound_queued_bytes(&self) -> usize {
        lock(&self.shared.inbound).bytes
    }

    pub fn is_connected(&self, machine: MachineId) -> bool {
        self.shared.is_connected(machine)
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
    /// Sampled local home transitions. An unselected candidate has unknown health.
    pub fn relay_health(&self) -> Vec<RelayHealth> {
        lock(&self.shared.health).iter().cloned().collect()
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

    /// Bulk payload bytes read from `from` since startup, including partial frames across reconnects.
    pub fn peer_bulk_bytes_in(&self, from: MachineId) -> u64 {
        lock(&self.shared.peer_bulk_bytes_in)
            .get(&from)
            .map_or(0, |bytes| bytes.load(Ordering::Relaxed))
    }

    /// Wakes the host on arrival, outbound bulk release, dial completion or a pending judgement.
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
        self.shared.stopping.store(true, Ordering::Release);
        self.shared.stop.send_replace(true);
        self.shared.dial_wake.notify_waiters();
        self.shared.inbound_drained.notify_waiters();
        let links = std::mem::take(&mut *lock(&self.shared.links));
        for (machine, link) in links {
            let outcome = if let Some(reason) = link.conn.close_reason() {
                Outcome::Closed(close_word(&reason))
            } else {
                link.conn.close(
                    VarInt::from_u32(CLOSE_STOPPING),
                    words::MESH_STOPPED.as_bytes(),
                );
                Outcome::Closed(words::MESH_STOPPED.into())
            };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_close_reasons_are_sanitized_before_entering_receipts() {
        assert_eq!(
            sanitize_close_reason(words::MACHINE_REVOKED.as_bytes()),
            words::MACHINE_REVOKED
        );
        assert_eq!(
            sanitize_close_reason(b"machine.unknown_machine"),
            "machine.unknown_machine"
        );
        assert_eq!(sanitize_close_reason(b""), words::CONNECTION_ENDED);
        assert_eq!(
            sanitize_close_reason(b"bad\nreason"),
            words::CONNECTION_ENDED
        );
        assert_eq!(
            sanitize_close_reason(b"\x1b[31mspoof"),
            words::CONNECTION_ENDED
        );
        assert_eq!(
            sanitize_close_reason(&vec![b'a'; MAX_CLOSE_WORD + 1]),
            words::CONNECTION_ENDED
        );
    }

    impl Shared {
        // Inject a complete batch without a stream reader.
        fn deliver(&self, machine: MachineId, frames: Vec<Vec<u8>>) -> bool {
            InboundReservation::new(self).deliver(machine, frames)
        }
    }

    fn fresh_identity() -> TransportIdentity {
        let mut ks = core_secret::Keystore::in_memory();
        let handle = ks.generate();
        let signer = ks
            .signer_for(&handle, core_replica::path::PURPOSE_TRANSPORT_BINDING)
            .unwrap();
        TransportIdentity::of_machine(&signer).unwrap()
    }

    #[test]
    fn duplicate_connection_tie_breaker_keeps_lower_machine_id_dialer_in_both_directions() {
        let a = fresh_identity().machine();
        let b = fresh_identity().machine();
        let (low, high) = if a < b { (a, b) } else { (b, a) };
        assert!(low < high);

        // From the lower machine id's viewpoint, its own Side::Dialed always wins over Side::Accepted.
        assert!(
            incoming_loses_duplicate_tie(low, high, Side::Dialed, Side::Accepted),
            "lower machine refuses incoming Accepted when it already holds Dialed"
        );
        assert!(
            !incoming_loses_duplicate_tie(low, high, Side::Accepted, Side::Dialed),
            "lower machine's incoming Dialed displaces existing Accepted"
        );

        // From the higher machine id's viewpoint, Side::Accepted (dialed by lower) always wins over Side::Dialed.
        assert!(
            incoming_loses_duplicate_tie(high, low, Side::Accepted, Side::Dialed),
            "higher machine refuses incoming Dialed when it already holds Accepted from lower"
        );
        assert!(
            !incoming_loses_duplicate_tie(high, low, Side::Dialed, Side::Accepted),
            "higher machine's incoming Accepted from lower displaces existing Dialed"
        );

        // Same-side reconnects always displace the older connection on both peers.
        for (me, peer) in [(low, high), (high, low)] {
            assert!(!incoming_loses_duplicate_tie(
                me,
                peer,
                Side::Dialed,
                Side::Dialed
            ));
            assert!(!incoming_loses_duplicate_tie(
                me,
                peer,
                Side::Accepted,
                Side::Accepted
            ));
        }
    }

    #[test]
    fn full_interactive_channel_rolls_back_both_lanes_and_close_releases_the_rest() {
        let (queues, rx) = Outbound::new();
        let to = fresh_identity().machine();
        for _ in 0..INTERACTIVE_QUEUE_BATCHES {
            assert!(queues.enqueue(to, vec![Vec::new()], 4, &[]).is_ok());
        }
        assert!(queues.enqueue(to, vec![vec![1]], 5, &[vec![2]]).is_err());
        assert_eq!(queues.bulk_queued.load(Ordering::Relaxed), 0);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), 0);
        assert_eq!(
            queues.interactive_bytes.load(Ordering::Relaxed),
            4 * INTERACTIVE_QUEUE_BATCHES
        );
        drop(rx);
        assert_eq!(queues.interactive_bytes.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn bulk_key_guard_releases_on_drop_and_backpressure_rollback() {
        let (queues, _rx) = Outbound::new();
        let to = fresh_identity().machine();
        let in_flight_bulk = Arc::default();
        let key = [3; 32];
        let enqueue = || queues.enqueue_keyed(to, &in_flight_bulk, key, &[vec![1]]);
        let (guard, pending) = enqueue().unwrap().unwrap();
        assert!(lock(&in_flight_bulk).contains(&key));
        drop(guard);
        assert!(lock(&in_flight_bulk).is_empty());
        drop(pending);

        let _full = PendingBulk::reserve(&queues, &vec![Vec::new(); MAX_BULK_QUEUED]).unwrap();
        let before = queues.bulk_room();
        assert_eq!(before.available_frames, 0);
        assert!(enqueue().is_err());
        assert!(lock(&in_flight_bulk).is_empty());
        assert_eq!(queues.bulk_room(), before);
    }

    #[test]
    fn bulk_writers_release_their_own_share_of_a_mixed_size_send() {
        let (queues, _rx) = Outbound::new();
        let small = 1 << 20;
        let large = MAX_BULK_OUTBOUND_BYTES - small;
        let frames = [vec![0; small], vec![0; large]];
        let mut pending = PendingBulk::reserve(&queues, &frames).unwrap();
        let first = pending.take_frame(small);
        let second = pending.take_frame(large);
        drop(pending);
        assert!(PendingBulk::reserve(&queues, &[vec![1]]).is_none());
        drop(first);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), large);
        assert!(PendingBulk::reserve(&queues, &frames[..1]).is_some());
        drop(second);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), 0);
        assert_eq!(queues.bulk_queued.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn partial_drains_keep_readers_asleep_until_the_watermark_clears() {
        use std::task::{Context, Poll, Waker};

        let mesh = Mesh::start(&fresh_identity(), MeshConfig::default(), true).unwrap();
        let peer = fresh_identity().machine();
        let large = INBOUND_BACKPRESSURE_BYTES + (1 << 20);
        lock(&mesh.shared.inbound).push_batch(
            peer,
            vec![vec![1], vec![2], vec![], vec![0; large], vec![3]],
        );
        let mut cx = Context::from_waker(Waker::noop());
        let mut wait = std::pin::pin!(mesh.shared.wait_inbound_room_until(std::future::pending()));
        let mut drained = std::pin::pin!(mesh.shared.inbound_drained.notified());
        assert!(wait.as_mut().poll(&mut cx).is_pending());
        assert!(drained.as_mut().poll(&mut cx).is_pending());
        assert_eq!(
            mesh.take_up_to(2 * inbound_frame_cost(1)),
            vec![(peer, vec![1]), (peer, vec![2])]
        );
        assert_eq!(mesh.take_up_to(0), vec![(peer, vec![])]);
        assert_eq!(
            mesh.inbound_queued_bytes(),
            inbound_frame_cost(large) + inbound_frame_cost(1)
        );
        assert!(lock(&mesh.shared.inbound).is_backpressured());
        assert!(drained.as_mut().poll(&mut cx).is_pending());
        assert!(wait.as_mut().poll(&mut cx).is_pending());
        let taken = mesh.take_up_to(1);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].1.len(), large);
        assert_eq!(mesh.inbound_queued_bytes(), inbound_frame_cost(1));
        assert_eq!(wait.as_mut().poll(&mut cx), Poll::Ready(true));
        assert_eq!(mesh.take(), vec![(peer, vec![3])]);
        assert_eq!(mesh.inbound_queued_bytes(), 0);
    }

    #[test]
    fn unfinished_batches_and_bulk_reads_share_room_until_cancellation() {
        use std::future::pending;
        use std::task::{Context, Poll, Waker};

        let mesh = Mesh::start(&fresh_identity(), MeshConfig::default(), true).unwrap();
        let shared = &mesh.shared;
        let mut cx = Context::from_waker(Waker::noop());
        let mut batch = InboundReservation::new(shared);
        let mut bulk = InboundReservation::new(shared);
        let half = INBOUND_BACKPRESSURE_BYTES / 2;
        let first = half - INBOUND_FRAME_OVERHEAD;
        assert_eq!(
            std::pin::pin!(batch.reserve(pending::<()>(), first, true)).poll(&mut cx),
            Poll::Ready(true)
        );
        let mut other = InboundReservation::new(shared);
        // Do not let another unfinished batch take room the first may still need.
        assert!(
            std::pin::pin!(other.reserve(pending::<()>(), 8, true))
                .poll(&mut cx)
                .is_pending()
        );
        let cost = inbound_frame_cost(half);
        assert_eq!(
            std::pin::pin!(bulk.reserve(pending::<()>(), cost, false)).poll(&mut cx),
            Poll::Ready(true)
        );
        assert!(lock(&shared.inbound).is_backpressured());
        {
            let mut next = std::pin::pin!(batch.reserve(pending::<()>(), half + 1, true));
            assert!(next.as_mut().poll(&mut cx).is_pending());
            drop(bulk);
            assert_eq!(next.as_mut().poll(&mut cx), Poll::Ready(true));
        }
        // The last block may cross an otherwise empty budget. A second stream must still wait.
        let last = INBOUND_FRAME_OVERHEAD;
        assert_eq!(
            std::pin::pin!(batch.reserve(pending::<()>(), last, false)).poll(&mut cx),
            Poll::Ready(true)
        );
        assert_eq!(
            lock(&shared.inbound).in_flight_bytes,
            INBOUND_BACKPRESSURE_BYTES + 1
        );
        {
            let mut read = std::pin::pin!(other.reserve(pending::<()>(), 8, true));
            assert!(read.as_mut().poll(&mut cx).is_pending());
            drop(batch);
            assert_eq!(read.as_mut().poll(&mut cx), Poll::Ready(true));
        }
        assert_eq!(lock(&shared.inbound).in_flight_bytes, 8);
        drop(other);
        assert_eq!(lock(&shared.inbound).in_flight_bytes, 0);
    }

    #[test]
    fn empty_frame_flood_triggers_inbound_backpressure_accounting() {
        assert!(inbound_frame_cost(0) > 0);
        assert_eq!(inbound_frame_cost(0), INBOUND_FRAME_OVERHEAD);
        assert_eq!(inbound_frame_cost(128), 128 + INBOUND_FRAME_OVERHEAD);
        assert_eq!(inbound_frame_cost(usize::MAX), usize::MAX);

        let local = fresh_identity();
        let peer1 = fresh_identity();
        let peer2 = fresh_identity();
        let (m1, m2) = (peer1.machine(), peer2.machine());
        let config = MeshConfig {
            listen: vec!["127.0.0.1:0".parse().unwrap()],
            ..MeshConfig::default()
        };
        let mesh = Mesh::start(&local, config, true).unwrap();
        mesh.shared.desk.offer(peer1.binding(), true).unwrap();
        mesh.shared.desk.offer(peer2.binding(), true).unwrap();
        let replica = BTreeSet::from([alpn::REPLICA.to_vec()]);
        mesh.follow(&mut |_, _| Judgement::Admitted(replica.clone()));

        // Valid zero-length frames below the watermark deliver normally and account strictly positive cost.
        assert!(mesh.shared.deliver(m1, vec![Vec::new(); 10]));
        {
            let inbound = lock(&mesh.shared.inbound);
            assert_eq!(inbound.frames.len(), 10);
            assert_eq!(inbound.bytes, 10 * inbound_frame_cost(0));
            assert!(inbound.bytes > 0);
            assert!(!inbound.is_backpressured());
        }
        assert!(
            mesh.handle
                .block_on(mesh.shared.wait_inbound_room_until(std::future::pending()))
        );

        // Flooding empty frames to MAX_INBOUND_FRAMES pauses wait_inbound_room until Mesh::take() drains.
        assert!(
            mesh.shared
                .deliver(m1, vec![Vec::new(); MAX_INBOUND_FRAMES - 10])
        );
        {
            let inbound = lock(&mesh.shared.inbound);
            assert_eq!(inbound.frames.len(), MAX_INBOUND_FRAMES);
            assert_eq!(inbound.bytes, MAX_INBOUND_FRAMES * inbound_frame_cost(0));
            assert!(inbound.is_backpressured());
        }
        let taken = mesh.handle.block_on(async {
            let mut wait = Box::pin(mesh.shared.wait_inbound_room_until(std::future::pending()));
            tokio::select! {
                biased;
                _ = &mut wait => panic!("wait_inbound_room must pause at MAX_INBOUND_FRAMES"),
                _ = tokio::task::yield_now() => {}
            }
            let taken = mesh.take();
            let resumed = tokio::time::timeout(Duration::from_secs(2), &mut wait)
                .await
                .expect("take() wakes paused inbound reader");
            assert!(resumed);
            taken
        });
        assert_eq!(taken.len(), MAX_INBOUND_FRAMES);
        {
            let inbound = lock(&mesh.shared.inbound);
            assert!(inbound.frames.is_empty());
            assert_eq!(inbound.bytes, 0);
            assert!(!inbound.is_backpressured());
        }

        // revoke() purges only the revoked peer's frames, recomputes inbound.bytes using inbound_frame_cost,
        // and wakes backpressured readers.
        assert!(
            mesh.shared
                .deliver(m1, vec![Vec::new(); MAX_INBOUND_FRAMES])
        );
        assert!(mesh.shared.deliver(
            m2,
            vec![Vec::new(), Vec::new(), Vec::new(), vec![0xAB; 100]]
        ));
        assert!(lock(&mesh.shared.inbound).is_backpressured());
        mesh.handle.block_on(async {
            let mut wait = Box::pin(mesh.shared.wait_inbound_room_until(std::future::pending()));
            tokio::select! {
                biased;
                _ = &mut wait => panic!("wait_inbound_room must pause before revoke()"),
                _ = tokio::task::yield_now() => {}
            }
            mesh.shared.revoke(m1);
            let resumed = tokio::time::timeout(Duration::from_secs(2), &mut wait)
                .await
                .expect("revoke() wakes paused inbound reader");
            assert!(resumed);
        });
        {
            let inbound = lock(&mesh.shared.inbound);
            assert_eq!(inbound.frames.len(), 4);
            assert_eq!(
                inbound.bytes,
                3 * inbound_frame_cost(0) + inbound_frame_cost(100)
            );
            assert!(!inbound.is_backpressured());
        }
        assert_eq!(mesh.take().len(), 4);
        assert_eq!(lock(&mesh.shared.inbound).bytes, 0);

        // Byte watermark also pauses readers independently of MAX_INBOUND_FRAMES (never deadlocking when empty).
        let mut queue = InboundQueue {
            bytes: INBOUND_BACKPRESSURE_BYTES,
            ..InboundQueue::default()
        };
        assert!(!queue.is_backpressured());
        queue.push_batch(m2, vec![Vec::new()]);
        queue.bytes = INBOUND_BACKPRESSURE_BYTES;
        assert!(queue.is_backpressured());
        assert_eq!(queue.take_all().len(), 1);
        assert_eq!(queue.bytes, 0);
        assert!(!queue.is_backpressured());
    }

    #[test]
    fn multi_frame_bulk_send_over_byte_cap_succeeds_on_empty_lane_and_backpressures_while_busy() {
        let (queues, mut rx) = Outbound::new();
        let to = fresh_identity().machine();
        let frame = 40 << 20;
        let bulk = [vec![0; frame], vec![0; frame]];
        let total = 2 * frame;
        assert!(total > MAX_BULK_OUTBOUND_BYTES);

        // On an empty bulk lane, a multi-frame bulk send over MAX_BULK_OUTBOUND_BYTES succeeds
        // (including alongside interactive frames) and reserves the exact byte and slot counts.
        let mut pending = queues
            .enqueue(to, vec![vec![1]], 5, &bulk)
            .expect("empty bulk lane accepts multi-frame bulk send over byte cap")
            .expect("bulk reservation");
        assert_eq!(queues.bulk_queued.load(Ordering::Relaxed), 2);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), total);
        assert_eq!(queues.interactive_bytes.load(Ordering::Relaxed), 5);

        // While non-empty, both bulk-only and mixed sends are rejected and roll back atomically.
        assert!(PendingBulk::reserve(&queues, &[vec![1]]).is_none());
        assert!(
            queues
                .enqueue(to, vec![vec![2]], 5, &[vec![3], vec![4]])
                .is_err()
        );
        assert_eq!(queues.bulk_queued.load(Ordering::Relaxed), 2);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), total);
        assert_eq!(queues.interactive_bytes.load(Ordering::Relaxed), 5);

        // Even after one frame completes, another send that would exceed MAX_BULK_OUTBOUND_BYTES
        // is still backpressured while bulk_bytes > 0 and rolls back its slot reservation.
        let first = pending.take_frame(frame);
        let second = pending.take_frame(frame);
        drop(pending);
        drop(first);
        assert_eq!(queues.bulk_queued.load(Ordering::Relaxed), 1);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), frame);
        assert!(PendingBulk::reserve(&queues, &bulk).is_none());
        assert_eq!(queues.bulk_queued.load(Ordering::Relaxed), 1);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), frame);

        // Dropping the remaining guard returns both bulk counters to zero.
        drop(second);
        assert_eq!(queues.bulk_queued.load(Ordering::Relaxed), 0);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), 0);
        assert!(rx.try_recv().is_ok());
        assert_eq!(queues.interactive_bytes.load(Ordering::Relaxed), 0);

        // Mixed interactive + multi-frame bulk (> byte cap) rolls back the bulk reservation
        // cleanly when the interactive lane refuses the send.
        assert!(
            queues
                .enqueue(to, vec![Vec::new()], MAX_INTERACTIVE_OUTBOUND_BYTES, &[])
                .is_ok()
        );
        assert!(queues.enqueue(to, vec![vec![1]], 5, &bulk).is_err());
        assert_eq!(queues.bulk_queued.load(Ordering::Relaxed), 0);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), 0);
        assert_eq!(
            queues.interactive_bytes.load(Ordering::Relaxed),
            MAX_INTERACTIVE_OUTBOUND_BYTES
        );
        drop(rx);
        assert_eq!(queues.interactive_bytes.load(Ordering::Relaxed), 0);

        // Direct PendingBulk::reserve on an empty lane reserves the exact sum and drops cleanly to 0.
        let reserved = PendingBulk::reserve(&queues, &bulk).unwrap();
        assert_eq!(queues.bulk_queued.load(Ordering::Relaxed), 2);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), total);
        drop(reserved);
        assert_eq!(queues.bulk_queued.load(Ordering::Relaxed), 0);
        assert_eq!(queues.bulk_bytes.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn zero_byte_multi_block_reservation_drop_clears_multi_block_active_and_wakes() {
        use std::future::pending;
        use std::task::{Context, Poll, Waker};

        let local = fresh_identity();
        let peer = fresh_identity();
        let peer_id = peer.machine();
        let config = MeshConfig {
            listen: vec!["127.0.0.1:0".parse().unwrap()],
            ..MeshConfig::default()
        };
        let mesh = Mesh::start(&local, config, true).unwrap();
        mesh.shared.desk.offer(peer.binding(), true).unwrap();
        let replica = BTreeSet::from([alpn::REPLICA.to_vec()]);
        mesh.follow(&mut |_, _| Judgement::Admitted(replica.clone()));

        let shared = &mesh.shared;
        let mut cx = Context::from_waker(Waker::noop());

        // Calling reserve(pending, 0, true) sets multi_block_active = true while bytes remains 0,
        // and blocks a second multi-block waiter.
        let mut zero = InboundReservation::new(shared);
        assert_eq!(
            std::pin::pin!(zero.reserve(pending::<()>(), 0, true)).poll(&mut cx),
            Poll::Ready(true)
        );
        assert_eq!(zero.bytes, 0);
        assert!(zero.multi_block);
        assert!(lock(&shared.inbound).multi_block_active);

        let mut waiter = InboundReservation::new(shared);
        {
            let mut wait_fut = std::pin::pin!(waiter.reserve(pending::<()>(), 8, true));
            assert!(wait_fut.as_mut().poll(&mut cx).is_pending());

            // Dropping the zero-byte reservation clears multi_block_active and wakes the paused waiter.
            drop(zero);
            assert!(!lock(&shared.inbound).multi_block_active);
            assert_eq!(wait_fut.as_mut().poll(&mut cx), Poll::Ready(true));
        }
        assert!(lock(&shared.inbound).multi_block_active);
        assert_eq!(lock(&shared.inbound).in_flight_bytes, 8);

        // deliver() on a multi-block reservation wakes waiters once after releasing the lock and
        // leaves Drop a no-op (so Drop neither double-releases a successor's multi_block_active
        // nor emits a second notify_waiters).
        let mut before_deliver = std::pin::pin!(shared.inbound_drained.notified());
        assert!(before_deliver.as_mut().poll(&mut cx).is_pending());

        let (armed_tx, armed_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
        let (after_tx, after_rx) = std::sync::mpsc::sync_channel::<(bool, bool, usize)>(1);
        let hook_state = Mutex::new(Some((
            mesh.shared.clone(),
            mesh.handle.clone(),
            armed_tx,
            armed_rx,
            done_rx,
            after_tx,
        )));
        mesh.set_wake(Arc::new(move || {
            let Some((shared, handle, armed_tx, armed_rx, done_rx, after_tx)) =
                lock(&hook_state).take()
            else {
                return;
            };
            assert!(!lock(&shared.inbound).multi_block_active);
            assert_eq!(lock(&shared.inbound).in_flight_bytes, 0);
            handle.spawn(async move {
                let mut successor = InboundReservation::new(&shared);
                assert!(successor.reserve(pending::<()>(), 4, true).await);
                let after_deliver = shared.inbound_drained.notified();
                tokio::pin!(after_deliver);
                assert!(!after_deliver.as_mut().enable());
                armed_tx.send(()).unwrap();
                let _ = done_rx.await;
                let mut cx = Context::from_waker(Waker::noop());
                let notified_again = after_deliver.as_mut().poll(&mut cx).is_ready();
                let still_active = lock(&shared.inbound).multi_block_active;
                let in_flight = lock(&shared.inbound).in_flight_bytes;
                drop(successor);
                after_tx
                    .send((notified_again, still_active, in_flight))
                    .unwrap();
            });
            armed_rx.recv().unwrap();
        }));

        assert!(waiter.deliver(peer_id, vec![vec![0xAB]]));
        *lock(&mesh.shared.wake) = None;

        assert_eq!(before_deliver.as_mut().poll(&mut cx), Poll::Ready(()));
        assert!(lock(&shared.inbound).multi_block_active);
        assert_eq!(lock(&shared.inbound).in_flight_bytes, 4);

        done_tx.send(()).unwrap();
        let (notified_again, still_active, in_flight) = after_rx.recv().unwrap();
        assert!(!notified_again);
        assert!(still_active);
        assert_eq!(in_flight, 4);
        assert!(!lock(&shared.inbound).multi_block_active);
        assert_eq!(lock(&shared.inbound).in_flight_bytes, 0);
        assert_eq!(mesh.take(), vec![(peer_id, vec![0xAB])]);

        // A rejected deliver() (unadmitted peer) on a zero-byte multi-block reservation still
        // releases multi_block_active and wakes waiters in Drop.
        let mut rejected = InboundReservation::new(shared);
        assert_eq!(
            std::pin::pin!(rejected.reserve(pending::<()>(), 0, true)).poll(&mut cx),
            Poll::Ready(true)
        );
        let mut after_reject = std::pin::pin!(shared.inbound_drained.notified());
        assert!(after_reject.as_mut().poll(&mut cx).is_pending());
        assert!(!rejected.deliver(fresh_identity().machine(), vec![vec![0xCD]]));
        assert!(!lock(&shared.inbound).multi_block_active);
        assert_eq!(after_reject.as_mut().poll(&mut cx), Poll::Ready(()));
    }
}
