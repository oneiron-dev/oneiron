//! Bounded multi-threaded read-worker pool and lock-free epoch snapshot dispatch for the door.
//!
//! Architecture:
//! - The single-writer door loop ([`Host::serve_on`]) remains the SOLE owner of `&mut Gate` and
//!   serializes all state-mutating calls, ticks, subscriptions, and group commits.
//! - After every turn or committing call, the door loop publishes an updated immutable
//!   `Arc<ReadPoolSnapshot>` into a double-buffered, cache-line-padded [`SnapshotSlot`] when
//!   `gate.store_snapshot_epoch()` advances. Publishing is O(1) and never blocks active readers.
//! - Pure-read calls (`GateReadView::is_offloadable_read`) are dispatched into a bounded FIFO
//!   queue served by a fixed pool of OS worker threads (`hosts/node` owns all thread spawning;
//!   `core/` spawns zero threads).
//! - Under mass agent-swarm spikes, when the bounded queue reaches capacity, the pool applies
//!   explicit backpressure by falling back gracefully to inline execution on the main loop
//!   (incrementing `inline_fallback` — never allocating unbounded queues or dropping requests).
//! - If a worker encounters any post-proof refusal (requiring a GA-1 refusal receipt), repeat
//!   call, daily Grant `last_use` update, pack `CoreCalls` escape, or snapshot fault, it routes
//!   the untouched request back to the main loop via the fallback channel (restoring any consumed
//!   challenge timestamp) and wakes the loop via `What::PeerWake`.

use super::ws_rpc::{self, Call, ParsedBatchCall, RpcBatch};
use super::{
    Answer, AnswerMeta, Asked, DOOR_ROWS_READ, Ends, LogReceipt, Params, Reply, Request, Side,
    What, call_parts_with, error, log_name, needs_report_reconcile, refused_call_for_declared,
    result, unix_ms,
};
use crate::challenges::Challenges;
use crate::forms::Forms;
use crate::{Host, ws};
use core_base::register::Name;
use core_gate::call::BoundKey;
use core_gate::call::read_view::PureReadOutcome;
use core_gate::types::{CallAnswer, CallId, CallReq, Clock, Times};
use core_gate::{Gate, GateReadView};
use core_pack_api::Declaration;
use core_people::Presented;
use core_secret::Signature;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeSet, VecDeque};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError, RwLock, Weak, mpsc};
use std::thread::JoinHandle;
use std::time::Instant;

/// Minimum worker thread count when the pool is enabled.
pub const MIN_WORKERS: usize = 2;
/// Default upper bound on auto-sized worker threads (`available_parallelism().clamp(2, 16)`).
pub const DEFAULT_MAX_WORKERS: usize = 16;
/// Hard ceiling on configured worker threads to prevent unbounded OS thread creation.
pub const MAX_WORKERS: usize = 64;
/// Default minimum bounded queue capacity when the pool is enabled.
pub const DEFAULT_MIN_QUEUE_CAPACITY: usize = 64;
/// Hard ceiling on bounded queue capacity so swarm spikes stay memory-bounded.
pub const MAX_QUEUE_CAPACITY: usize = 4096;

/// Runtime configuration for the door's bounded read-worker pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadPoolConfig {
    /// Number of dedicated read-worker threads (`0` disables offloading and runs all reads inline).
    pub workers: usize,
    /// Maximum number of queued read jobs waiting for a worker before graceful inline fallback.
    pub queue_capacity: usize,
}

impl ReadPoolConfig {
    /// Disables off-loop read offloading (every call executes inline on the door loop).
    pub const fn disabled() -> Self {
        Self {
            workers: 0,
            queue_capacity: 0,
        }
    }

    /// Creates a bounded configuration clamped within safe process limits.
    pub fn bounded(workers: usize, queue_capacity: usize) -> Self {
        if workers == 0 {
            return Self::disabled();
        }
        let workers = workers.clamp(1, MAX_WORKERS);
        let queue_capacity = queue_capacity.clamp(1, MAX_QUEUE_CAPACITY);
        Self {
            workers,
            queue_capacity,
        }
    }

    /// Default queue capacity for `workers` threads.
    pub fn default_queue_capacity_for(workers: usize) -> usize {
        if workers == 0 {
            return 0;
        }
        workers
            .saturating_mul(16)
            .clamp(DEFAULT_MIN_QUEUE_CAPACITY, MAX_QUEUE_CAPACITY)
    }

    /// True when at least one worker thread and one queue slot are configured.
    pub const fn is_enabled(self) -> bool {
        self.workers > 0 && self.queue_capacity > 0
    }
}

impl Default for ReadPoolConfig {
    fn default() -> Self {
        let cpus = std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(MIN_WORKERS);
        let workers = cpus.clamp(MIN_WORKERS, DEFAULT_MAX_WORKERS);
        let queue_capacity = Self::default_queue_capacity_for(workers);
        Self {
            workers,
            queue_capacity,
        }
    }
}

static CONFIG: OnceLock<RwLock<ReadPoolConfig>> = OnceLock::new();

fn config_cell() -> &'static RwLock<ReadPoolConfig> {
    CONFIG.get_or_init(|| RwLock::new(ReadPoolConfig::default()))
}

/// Installs the process-wide read-pool configuration (called by `hosts/home` at startup).
pub fn install_config(config: ReadPoolConfig) {
    let normalized = if config.workers == 0 {
        ReadPoolConfig::disabled()
    } else {
        ReadPoolConfig::bounded(config.workers, config.queue_capacity)
    };
    *config_cell()
        .write()
        .unwrap_or_else(PoisonError::into_inner) = normalized;
}

/// Returns the currently active process-wide read-pool configuration.
pub fn active_config() -> ReadPoolConfig {
    *config_cell().read().unwrap_or_else(PoisonError::into_inner)
}

/// Immutable published bundle loaded by read workers with zero writer contention.
pub struct ReadPoolSnapshot {
    pub epoch: u64,
    pub store_epoch: u64,
    pub seq: u64,
    pub view: GateReadView,
    /// Proof of identity only. The view judges standing and authority anew on every call.
    pub owner_bound: Option<BoundKey>,
}

/// Cache-line-padded double-buffer cell so alternating slots never false-share.
#[repr(align(64))]
struct PaddedSnapshotCell {
    cell: RwLock<Option<(u64, Arc<ReadPoolSnapshot>)>>,
}

impl PaddedSnapshotCell {
    fn new(initial: Option<(u64, Arc<ReadPoolSnapshot>)>) -> Self {
        Self {
            cell: RwLock::new(initial),
        }
    }
}

/// Double-buffered atomic-epoch publisher for [`ReadPoolSnapshot`].
///
/// The main single-writer loop publishes a fresh [`GateReadView`] into the inactive slot,
/// advances `epoch` with `Ordering::Release`, clears the superseded slot, and drops the old
/// `Arc<ReadPoolSnapshot>` outside every lock. Concurrent workers acquire the latest snapshot
/// via `Ordering::Acquire` and a short slot read, retrying if the epoch flipped.
pub struct SnapshotSlot {
    epoch: AtomicU64,
    store_epoch: AtomicU64,
    slots: [PaddedSnapshotCell; 2],
    writer_gate: Mutex<()>,
}

impl SnapshotSlot {
    /// Creates a slot initialized at epoch 1 with `view`.
    pub fn new(view: GateReadView) -> Self {
        Self::new_with_owner(view, None)
    }

    fn new_with_owner(view: GateReadView, owner_bound: Option<BoundKey>) -> Self {
        let store_epoch = view.snapshot_epoch();
        let seq = view.seq();
        let initial = Arc::new(ReadPoolSnapshot {
            epoch: 1,
            store_epoch,
            seq,
            view,
            owner_bound,
        });
        Self {
            epoch: AtomicU64::new(1),
            store_epoch: AtomicU64::new(store_epoch),
            slots: [
                PaddedSnapshotCell::new(None),
                PaddedSnapshotCell::new(Some((1, initial))),
            ],
            writer_gate: Mutex::new(()),
        }
    }

    /// Current publication epoch.
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Store snapshot epoch of the currently published [`GateReadView`].
    pub fn store_epoch(&self) -> u64 {
        self.store_epoch.load(Ordering::Acquire)
    }

    /// Clone only the Arc, never holding a slot lock while running a read.
    pub fn load(&self) -> Arc<ReadPoolSnapshot> {
        loop {
            let epoch = self.epoch.load(Ordering::Acquire);
            let slot = &self.slots[(epoch & 1) as usize];
            let guard = match slot.cell.try_read() {
                Ok(guard) => guard,
                Err(std::sync::TryLockError::WouldBlock) => continue,
                Err(std::sync::TryLockError::Poisoned(err)) => err.into_inner(),
            };
            // A delayed reader can find this slot already reused for a not-yet-published
            // generation. Never return that generation ahead of the Release store.
            if let Some((slot_epoch, snap)) = guard.as_ref()
                && *slot_epoch == epoch
            {
                return Arc::clone(snap);
            }
        }
    }

    /// Publishes `view` as the next immutable snapshot epoch in O(1), dropping any superseded
    /// snapshot outside every lock.
    pub fn publish(&self, view: GateReadView) -> u64 {
        self.publish_with_owner(view, None)
    }

    fn publish_with_owner(&self, view: GateReadView, owner_bound: Option<BoundKey>) -> u64 {
        let _writer = self
            .writer_gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let current = self.epoch.load(Ordering::Relaxed);
        let next = current + 1;
        let prev_idx = (current & 1) as usize;
        let next_idx = (next & 1) as usize;
        let store_epoch = view.snapshot_epoch();
        let seq = view.seq();
        let published = Arc::new(ReadPoolSnapshot {
            epoch: next,
            store_epoch,
            seq,
            view,
            owner_bound,
        });
        let displaced_next = {
            let mut guard = self.slots[next_idx]
                .cell
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            guard.replace((next, published))
        };
        self.store_epoch.store(store_epoch, Ordering::Release);
        self.epoch.store(next, Ordering::Release);
        let displaced_prev = {
            let mut guard = self.slots[prev_idx]
                .cell
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            guard.take()
        };
        drop(_writer);
        drop(displaced_next);
        drop(displaced_prev);
        next
    }
}

/// Point-in-time observability counters for the door's read-worker pool (`host.read_pool:`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadPoolMetrics {
    pub workers: usize,
    pub queue_capacity: usize,
    pub dispatched: u64,
    pub inline_fallback: u64,
    pub queue_depth: u64,
    pub peak_concurrency: u64,
    pub snapshot_epoch: u64,
}

#[derive(Default)]
struct MetricCounters {
    dispatched: AtomicU64,
    inline_fallback: AtomicU64,
    queue_depth: AtomicU64,
    in_flight: AtomicU64,
    active_threads: AtomicU64,
    peak_concurrency: AtomicU64,
}

impl MetricCounters {
    fn observe_active(&self) -> u64 {
        let now = self.active_threads.fetch_add(1, Ordering::AcqRel) + 1;
        self.peak_concurrency.fetch_max(now, Ordering::AcqRel);
        now
    }

    fn leave_active(&self) {
        self.active_threads.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Request returned by a read worker for inline execution on the main single-writer loop.
pub(super) struct FallbackWork {
    pub(super) one: Asked,
    pub(super) restored_asked: Option<(CallId, Times)>,
}

enum PoolJob {
    Line(LineReadJob),
    DirectLine(DirectLineReadJob),
    Bound(BoundReadJob),
    Rpc(RpcReadJob),
    RpcBatch(RpcBatchReadJob),
}

struct RpcJob<T> {
    request: T,
    complete: ws::Complete<ws::Answer>,
    came: Instant,
    times: Times,
    snapshot: Arc<ReadPoolSnapshot>,
}

type RpcReadJob = RpcJob<Call>;
type RpcBatchReadJob = RpcJob<RpcBatch>;

impl<T> RpcJob<T> {
    fn fallback(self, shared: &PoolShared, what: fn(Box<T>) -> What) {
        shared.return_fallback(FallbackWork {
            one: Asked::rpc(what(Box::new(self.request)), self.complete, self.came),
            restored_asked: None,
        });
    }
}

struct LineRead {
    one: Asked,
    id: Value,
    req: CallReq,
    model: bool,
    omit_raw: bool,
    snapshot: Arc<ReadPoolSnapshot>,
}

struct LineReadJob {
    line: LineRead,
    asked: Times,
    times: Times,
    restored_asked: Option<(CallId, Times)>,
    pending: Option<mpsc::Sender<()>>,
}

struct DirectLineReadJob {
    line: LineRead,
    times: Times,
    owner_bound: BoundKey,
}

struct BoundReadJob {
    bound: BoundKey,
    req: CallReq,
    times: Times,
    snapshot: Arc<ReadPoolSnapshot>,
    reply: mpsc::Sender<PureReadOutcome>,
}

struct QueueState {
    jobs: VecDeque<PoolJob>,
    closed: bool,
}

/// The host's clock and framing rules stay the same across snapshot publications.
pub(super) struct ReadContext<'a> {
    // Borrowed only during pool startup, never shared with a connection or worker.
    host: Option<&'a Host>,
    forms: Arc<Forms>,
    clock: Arc<dyn Clock + Send + Sync>,
    place_from_input: BTreeSet<Name>,
}

impl<'a> From<&'a Host> for ReadContext<'a> {
    fn from(host: &'a Host) -> Self {
        Self {
            host: Some(host),
            forms: host.forms.clone(),
            clock: host.clock.clone(),
            place_from_input: host.place_from_input.clone(),
        }
    }
}

// The bound-request test supplies already-framed requests and its own clock per dispatch.
#[cfg(test)]
impl From<Arc<Forms>> for ReadContext<'_> {
    fn from(forms: Arc<Forms>) -> Self {
        Self {
            host: None,
            forms,
            clock: Arc::new(crate::outside::SystemClock),
            place_from_input: BTreeSet::new(),
        }
    }
}

struct PoolShared {
    config: ReadPoolConfig,
    queue: Mutex<QueueState>,
    available: Condvar,
    slot: SnapshotSlot,
    receiving: AtomicBool,
    asked: Option<Arc<Mutex<Challenges>>>,
    stopping: Arc<AtomicBool>,
    forms: Arc<Forms>,
    clock: Arc<dyn Clock + Send + Sync>,
    place_from_input: BTreeSet<Name>,
    linked: Arc<Vec<Declaration>>,
    metrics: MetricCounters,
    pending_fallbacks: AtomicU64,
    fallback_tx: mpsc::Sender<FallbackWork>,
    wake_tx: mpsc::Sender<Asked>,
    waiting: Arc<AtomicBool>,
    peer_wake_pending: Arc<AtomicBool>,
    trace: bool,
}

impl PoolShared {
    // Stamp before checking for a receive, and load the view last. A take that starts
    // later is after this read's stamp. For an earlier take, either defer to the
    // writer or acquire the view it published before clearing `receiving`.
    fn direct_snapshot(&self) -> Option<(Times, Arc<ReadPoolSnapshot>)> {
        let times = self.clock.now();
        if self.receiving.load(Ordering::Acquire) {
            return None;
        }
        Some((times, self.slot.load()))
    }

    fn direct_challenge(&self, request: Request<'_>) -> Option<(String, AnswerMeta)> {
        let params: Params = request
            .params
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose()
            .ok()?
            .unwrap_or_default();
        let (times, snapshot) = self.direct_snapshot()?;
        // Validate every name and build the reply outside the critical section.
        // A malformed list must go back to the writer without publishing a prefix.
        let mut calls = Vec::new();
        let reply = super::challenge_reply(&params, |call| {
            calls.push(call);
            snapshot.view.challenge_for(call, times)
        })
        .ok()?;
        {
            let mut asked = self
                .asked
                .as_ref()?
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.stopping.load(Ordering::Acquire) {
                return None;
            }
            asked.insert_all(&calls, times);
        }
        let reply = super::with_host_moments(reply, snapshot.view.active_host_moments());
        let mut meta = AnswerMeta::single(Some("challenge"), params.verb.as_deref());
        meta.result(&reply);
        Some((result(request.id.unwrap_or(Value::Null), reply), meta))
    }

    /// Take and enqueue as one operation with respect to other challenges. A full
    /// queue must not leave a gap in which a caller can miss its live challenge.
    #[allow(clippy::result_large_err)]
    fn enqueue_signed(
        &self,
        line: LineRead,
        times: Times,
        pending: Option<&mpsc::Sender<()>>,
    ) -> Result<(), Asked> {
        let Some(shared) = &self.asked else {
            return Err(line.one);
        };
        let mut waiting = shared.lock().unwrap_or_else(PoisonError::into_inner);
        let call = line.req.call;
        if self.stopping.load(Ordering::Acquire) {
            return Err(line.one);
        }
        let Some(asked) = waiting.remove(&call) else {
            return Err(line.one);
        };
        let job = LineReadJob {
            line,
            asked,
            times,
            restored_asked: Some((call, asked)),
            pending: pending.cloned(),
        };
        self.enqueue(job, PoolJob::Line).map_err(|job| {
            waiting.insert(call, asked);
            job.line.one
        })
    }

    fn enqueue<T>(&self, job: T, wrap: fn(T) -> PoolJob) -> Result<(), T> {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        // Returned work still occupies a slot until the writer takes it back. Otherwise
        // a sustained stream of refusals could bypass the bound via the return channel.
        let waiting = queue.jobs.len() as u64 + self.pending_fallbacks.load(Ordering::Acquire);
        if queue.closed || waiting >= self.config.queue_capacity as u64 {
            self.metrics.inline_fallback.fetch_add(1, Ordering::Relaxed);
            return Err(job);
        }
        queue.jobs.push_back(wrap(job));
        self.metrics
            .queue_depth
            .store(queue.jobs.len() as u64, Ordering::Relaxed);
        self.metrics.dispatched.fetch_add(1, Ordering::Relaxed);
        self.metrics.in_flight.fetch_add(1, Ordering::AcqRel);
        drop(queue);
        self.available.notify_one();
        Ok(())
    }

    fn wake_door_loop(&self) {
        if !self.peer_wake_pending.swap(true, Ordering::SeqCst) {
            let _ = self.wake_tx.send(Asked {
                what: What::PeerWake,
                reply: Reply::None,
                came: Instant::now(),
                steps: None,
                items: Vec::new(),
            });
            self.waiting.store(true, Ordering::SeqCst);
        }
    }

    fn return_fallback(&self, fallback: FallbackWork) {
        self.metrics.inline_fallback.fetch_add(1, Ordering::Relaxed);
        // Increment pending_fallbacks BEFORE sending and BEFORE decrementing in_flight so
        // `is_idle()` never observes a transient zero during handoff back to the door loop.
        self.pending_fallbacks.fetch_add(1, Ordering::AcqRel);
        if self.fallback_tx.send(fallback).is_err() {
            self.pending_fallbacks.fetch_sub(1, Ordering::AcqRel);
            return;
        }
        self.wake_door_loop();
    }
}

fn line_call(line: &str) -> Option<(Value, Params)> {
    call_request(serde_json::from_str(line).ok()?)
}

fn call_request(request: Request<'_>) -> Option<(Value, Params)> {
    if request.method.as_deref() != Some("call") {
        return None;
    }
    let params: Params = serde_json::from_str(request.params?.get()).ok()?;
    (params.taken != Some(true)).then_some((request.id.unwrap_or(Value::Null), params))
}

fn needs_writer(verb: &Name) -> bool {
    needs_report_reconcile(verb)
        || *verb == pack_model_routing::verbs::ATTEMPT_FREE_UNKEPT
        || *verb == core_gate::core_body::part_b::oauth::CODE
        || *verb == core_gate::core_body::part_b::people::INVITE
        || *verb == core_gate::core_body::part_b::machine::SHOW_LINK
}

fn eligible(call: &Call, view: &GateReadView) -> bool {
    call.acts.is_empty() && !needs_writer(call.verb()) && view.is_offloadable_read(call.verb())
}

/// Submission only. An idle connection may outlive the host during an engine swap;
/// it must not keep the snapshot (and the old store's writer lock) alive.
#[derive(Clone)]
pub(super) struct ReadPoolHandle(Weak<PoolShared>);

type NotQueued<T> = (T, ws::Complete<ws::Answer>);

impl ReadPoolHandle {
    fn enabled(&self) -> Option<Arc<PoolShared>> {
        self.0.upgrade().filter(|shared| shared.config.is_enabled())
    }

    /// An unprofiled single request on either Unix socket. Only an unproved
    /// Owners call can borrow the snapshot's bound machine key.
    pub(super) fn try_offload_direct_line(
        &self,
        line: String,
        side: Side,
        stream: &Arc<UnixStream>,
        came: Instant,
    ) -> Result<mpsc::Receiver<Answer>, String> {
        let Some(shared) = self.enabled() else {
            return Err(line);
        };
        if shared.stopping.load(Ordering::Acquire) || line.trim_start().starts_with('[') {
            return Err(line);
        }
        let Ok(request) = serde_json::from_str::<Request<'_>>(&line) else {
            return Err(line);
        };
        if request.method.as_deref() == Some("challenge") {
            let Some((reply, meta)) = shared.direct_challenge(request) else {
                return Err(line);
            };
            let (one, answer) = Asked::line(What::Line { line, side, meta }, stream, came, None);
            one.answer_with(reply, Ends::Nothing, None);
            return Ok(answer);
        }
        let Some((id, params)) = call_request(request) else {
            return Err(line);
        };
        let model = params.model_view();
        let omit_raw = params.omits_raw();
        let Ok((call, verb, input, place, presented)) =
            call_parts_with(&shared.forms, &shared.place_from_input, params, side)
        else {
            return Err(line);
        };
        if needs_writer(&verb) {
            return Err(line);
        }
        let Some((times, snapshot)) = shared.direct_snapshot() else {
            return Err(line);
        };
        if !snapshot.view.is_offloadable_read(&verb) {
            return Err(line);
        }
        let (presented, owner_bound) = match presented {
            Some(proof) => (proof, None),
            None if side == Side::Owners => {
                let Some(bound) = snapshot.owner_bound.clone() else {
                    return Err(line);
                };
                // Only the bound entry accepts this placeholder.
                let proof = Presented::Key {
                    key: bound.key(),
                    signature: Signature::from_stored(&[0]).expect("a format byte"),
                };
                (proof, Some(bound))
            }
            None => return Err(line),
        };
        let what = What::Line {
            line,
            side,
            meta: AnswerMeta::default(),
        };
        let (one, answer) = Asked::line(what, stream, came, None);
        let line = LineRead {
            one,
            id,
            req: CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            model,
            omit_raw,
            snapshot,
        };
        let queued = match owner_bound {
            Some(owner_bound) => {
                let job = DirectLineReadJob {
                    line,
                    times,
                    owner_bound,
                };
                shared
                    .enqueue(job, PoolJob::DirectLine)
                    .map_err(|job| job.line.one)
            }
            None => shared.enqueue_signed(line, times, None),
        };
        queued.map_err(|one| {
            let What::Line { line, .. } = one.what else {
                unreachable!("only a Unix line is submitted here")
            };
            line
        })?;
        Ok(answer)
    }

    #[cfg(test)]
    fn try_offload_owner_line(
        &self,
        line: String,
        side: Side,
        stream: &Arc<UnixStream>,
        came: Instant,
    ) -> Result<mpsc::Receiver<Answer>, String> {
        self.try_offload_direct_line(line, side, stream, came)
    }

    #[allow(clippy::result_large_err)]
    pub(super) fn try_offload_rpc(
        &self,
        call: Call,
        complete: ws::Complete<ws::Answer>,
        came: Instant,
    ) -> Result<(), NotQueued<Call>> {
        self.try_submit(call, complete, came, eligible, PoolJob::Rpc)
    }

    #[allow(clippy::result_large_err)]
    pub(super) fn try_offload_rpc_batch(
        &self,
        batch: RpcBatch,
        complete: ws::Complete<ws::Answer>,
        came: Instant,
    ) -> Result<(), NotQueued<RpcBatch>> {
        self.try_submit(
            batch,
            complete,
            came,
            |batch, view| {
                batch.subs.is_empty()
                    && !batch.calls.is_empty()
                    && batch.calls.iter().all(
                        |item| matches!(item, ParsedBatchCall::Ready(call) if eligible(call, view)),
                    )
            },
            PoolJob::RpcBatch,
        )
    }

    fn try_submit<T>(
        &self,
        request: T,
        complete: ws::Complete<ws::Answer>,
        came: Instant,
        eligible: fn(&T, &GateReadView) -> bool,
        wrap: fn(RpcJob<T>) -> PoolJob,
    ) -> Result<(), NotQueued<T>> {
        let Some(shared) = self.enabled() else {
            return Err((request, complete));
        };
        // Check every item against the very view the worker will use.
        let Some((times, snapshot)) = shared.direct_snapshot() else {
            return Err((request, complete));
        };
        if !eligible(&request, &snapshot.view) {
            return Err((request, complete));
        }
        let job = RpcJob {
            request,
            complete,
            came,
            times,
            snapshot,
        };
        shared
            .enqueue(job, wrap)
            .map_err(|job| (job.request, job.complete))
    }
}

/// Writer-only admission state. A keyless Gate needs a new store epoch, not another
/// signing attempt on each tick. A signed challenge refused at open can retry once
/// the authority clock advances. Neither case puts a signer on a worker.
struct OwnerBinding {
    retry_after: AtomicU64,
    nonce: Cell<u64>,
}

impl OwnerBinding {
    fn bind_owner_key(&self, gate: &Gate, times: Times, nonce: u64) -> Option<BoundKey> {
        self.nonce.set(nonce);
        self.retry_after.store(u64::MAX, Ordering::Relaxed);
        let call = CallId::of(&[b"door.owner_read_pool_bind", &nonce.to_le_bytes()]);
        let presented = gate.present_signing_key(call, times)?;
        let bound = gate.bind_key(call, &presented, times).ok();
        if bound.is_none() {
            self.retry_after.store(times.authority.0, Ordering::Relaxed);
        }
        bound
    }
}

/// Bounded multi-threaded read-worker pool owned by [`Host::serve_on`].
pub struct ReadPool {
    shared: Arc<PoolShared>,
    owner: OwnerBinding,
    fallback_rx: mpsc::Receiver<FallbackWork>,
    threads: Vec<JoinHandle<()>>,
    last_logged_total: u64,
}

impl ReadPool {
    /// Starts the bounded read-worker pool with `config` and initial committed `view`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start<'a>(
        config: ReadPoolConfig,
        view: GateReadView,
        context: impl Into<ReadContext<'a>>,
        linked: Vec<Declaration>,
        wake_tx: mpsc::Sender<Asked>,
        waiting: Arc<AtomicBool>,
        peer_wake_pending: Arc<AtomicBool>,
        trace: bool,
    ) -> Self {
        let config = ReadPoolConfig::bounded(config.workers, config.queue_capacity);
        let (fallback_tx, fallback_rx) = mpsc::channel();
        let ReadContext {
            host,
            forms,
            clock,
            place_from_input,
        } = context.into();
        let owner = OwnerBinding {
            retry_after: AtomicU64::new(u64::MAX),
            nonce: Cell::new(0),
        };
        let owner_bound = host
            .filter(|_| config.is_enabled())
            .and_then(|host| owner.bind_owner_key(&host.gate, clock.now(), 1));
        let shared = Arc::new(PoolShared {
            config,
            queue: Mutex::new(QueueState {
                jobs: VecDeque::with_capacity(config.queue_capacity.min(256)),
                closed: !config.is_enabled(),
            }),
            available: Condvar::new(),
            slot: SnapshotSlot::new_with_owner(view, owner_bound),
            receiving: AtomicBool::new(false),
            asked: host.map(|host| Arc::clone(&host.asked.shared)),
            stopping: host
                .map(|host| Arc::clone(&host.stopping))
                .unwrap_or_default(),
            forms,
            clock,
            place_from_input,
            linked: Arc::new(linked),
            metrics: MetricCounters::default(),
            pending_fallbacks: AtomicU64::new(0),
            fallback_tx,
            wake_tx,
            waiting,
            peer_wake_pending,
            trace,
        });
        let mut threads = Vec::with_capacity(config.workers);
        if config.is_enabled() {
            for idx in 0..config.workers {
                let shared = Arc::clone(&shared);
                let builder = std::thread::Builder::new().name(format!("door-read-{idx}"));
                match builder.spawn(move || run_pool_thread(shared)) {
                    Ok(handle) => threads.push(handle),
                    Err(e) => {
                        eprintln!("host.read_pool: failed to spawn read thread {idx}: {e}");
                        break;
                    }
                }
            }
            if threads.is_empty() {
                let mut state = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
                state.closed = true;
            }
        }
        Self {
            shared,
            owner,
            fallback_rx,
            threads,
            last_logged_total: 0,
        }
    }

    pub(super) fn handle(&self) -> ReadPoolHandle {
        ReadPoolHandle(Arc::downgrade(&self.shared))
    }

    pub(super) fn queue_capacity(&self) -> usize {
        self.shared.config.queue_capacity
    }

    /// From the path take through publication, new reads must pass through the writer.
    /// Reopen direct admission before the rest of the turn, even on a busy door.
    pub(crate) fn publish_receive<T>(
        &self,
        host: &mut Host,
        receive: impl FnOnce(&mut Host) -> T,
    ) -> T {
        self.shared.receiving.store(true, Ordering::SeqCst);
        let received = receive(host);
        self.sync_view(&host.gate);
        self.shared.receiving.store(false, Ordering::Release);
        received
    }

    /// A valid binding or an absent signer needs only atomic checks between publications.
    pub fn sync_view(&self, gate: &Gate) -> u64 {
        let slot = &self.shared.slot;
        if self.threads.is_empty() {
            return slot.epoch();
        }
        let changed = slot.store_epoch() != gate.store_snapshot_epoch();
        let retry_after = self.owner.retry_after.load(Ordering::Relaxed);
        if !changed && retry_after == u64::MAX {
            return slot.epoch();
        }
        let now = self.shared.clock.now();
        if !changed && now.authority.0 <= retry_after {
            return slot.epoch();
        }

        let previous = slot.load();
        let view = if changed {
            gate.read_view()
        } else {
            previous.view.clone()
        };
        let owner_bound = previous
            .owner_bound
            .as_ref()
            .filter(|bound| view.check_bound(bound, now).is_ok())
            .cloned()
            .or_else(|| {
                let nonce = self.owner.nonce.get().wrapping_add(1);
                self.owner.bind_owner_key(gate, now, nonce)
            });
        if !changed && owner_bound.is_none() {
            return previous.epoch;
        }
        slot.publish_with_owner(view, owner_bound)
    }

    /// True when no read job is queued, running on a worker, or waiting on the fallback channel.
    pub fn is_idle(&self) -> bool {
        self.shared.metrics.in_flight.load(Ordering::Acquire) == 0
            && self.shared.pending_fallbacks.load(Ordering::Acquire) == 0
    }

    /// Current observability counters snapshot.
    pub fn metrics(&self) -> ReadPoolMetrics {
        ReadPoolMetrics {
            workers: self.threads.len(),
            queue_capacity: self.shared.config.queue_capacity,
            dispatched: self.shared.metrics.dispatched.load(Ordering::Relaxed),
            inline_fallback: self.shared.metrics.inline_fallback.load(Ordering::Relaxed),
            queue_depth: self.shared.metrics.queue_depth.load(Ordering::Relaxed),
            peak_concurrency: self.shared.metrics.peak_concurrency.load(Ordering::Relaxed),
            snapshot_epoch: self.shared.slot.epoch(),
        }
    }

    /// Emits a `host.read_pool:` metrics line when door tracing is enabled and activity occurred.
    pub fn log_metrics_if_changed(&mut self) {
        if !self.shared.trace {
            return;
        }
        let m = self.metrics();
        let total = m.dispatched + m.inline_fallback;
        if total == self.last_logged_total {
            return;
        }
        self.last_logged_total = total;
        eprintln!(
            "host.read_pool: {} workers={} queue_cap={} dispatched={} inline_fallback={} queue_depth={} peak_concurrency={} snapshot_epoch={}",
            unix_ms(),
            m.workers,
            m.queue_capacity,
            m.dispatched,
            m.inline_fallback,
            m.queue_depth,
            m.peak_concurrency,
            m.snapshot_epoch,
        );
    }

    pub(super) fn wake_for_fallbacks(&self) {
        if self.shared.pending_fallbacks.load(Ordering::Acquire) != 0 {
            self.shared.wake_door_loop();
        }
    }

    /// Receives the next job that fell back from a read worker to the main loop, if any.
    pub(super) fn try_recv_fallback(&self) -> Option<FallbackWork> {
        let item = self.fallback_rx.try_recv().ok()?;
        self.shared.pending_fallbacks.fetch_sub(1, Ordering::AcqRel);
        Some(item)
    }

    #[allow(clippy::result_large_err)]
    pub(super) fn try_offload(
        &self,
        host: &mut Host,
        one: Asked,
        pending: &mpsc::Sender<()>,
    ) -> Result<(), Asked> {
        match one.what {
            What::Line { .. } => self.try_offload_line(host, one, pending),
            // Only admitted connections may complete independently of the turn. An internal
            // caller without a connection still expects its answer before the next turn.
            What::Rpc(ref call) if call.conn().is_some() => self.try_offload_rpc(one),
            What::RpcBatch(_) => self.try_offload_rpc_batch(one),
            _ => Err(one),
        }
    }

    #[allow(clippy::result_large_err)]
    pub(super) fn try_offload_rpc(&self, one: Asked) -> Result<(), Asked> {
        let Asked {
            what: What::Rpc(call),
            reply: Reply::Rpc(complete),
            came,
            ..
        } = one
        else {
            return Err(one);
        };
        self.handle()
            .try_offload_rpc(*call, complete, came)
            .map_err(|(call, complete)| Asked::rpc(What::Rpc(Box::new(call)), complete, came))
    }

    #[allow(clippy::result_large_err)]
    pub(super) fn try_offload_rpc_batch(&self, one: Asked) -> Result<(), Asked> {
        let Asked {
            what: What::RpcBatch(batch),
            reply: Reply::Rpc(complete),
            came,
            ..
        } = one
        else {
            return Err(one);
        };
        self.handle()
            .try_offload_rpc_batch(*batch, complete, came)
            .map_err(|(batch, complete)| {
                Asked::rpc(What::RpcBatch(Box::new(batch)), complete, came)
            })
    }

    /// Attempts to offload a door `What::Line` pure-read call onto the bounded read-worker pool.
    ///
    /// Returns `Ok(())` when the call has been accepted by a worker (the caller must NOT execute
    /// it inline), or `Err(one)` with the original untouched [`Asked`] when the call is not an
    /// offloadable pure read or the bounded queue is full (graceful inline backpressure).
    #[allow(clippy::result_large_err)]
    pub(super) fn try_offload_line(
        &self,
        host: &mut Host,
        one: Asked,
        pending: &mpsc::Sender<()>,
    ) -> Result<(), Asked> {
        if self.threads.is_empty() || one.steps.is_some() {
            return Err(one);
        }
        let What::Line { line, side, .. } = &one.what else {
            return Err(one);
        };
        let side = *side;
        let Some((id, params)) = line_call(line) else {
            return Err(one);
        };
        let Some(verb_str) = params.verb.as_deref() else {
            return Err(one);
        };
        let Ok(verb_name) = Name::parse(verb_str) else {
            return Err(one);
        };
        if needs_writer(&verb_name) {
            return Err(one);
        }

        // Synchronize to the latest committed Gate epoch before capturing this call's snapshot
        // so strict commit-order linearizability holds for every caller.
        self.sync_view(&host.gate);
        let snapshot = self.shared.slot.load();
        if !snapshot.view.is_offloadable_read(&verb_name) {
            return Err(one);
        }

        let model = params.model_view();
        let omit_raw = params.omits_raw();
        let Ok((call, verb, input, place, presented)) = host.call_parts(params, side) else {
            return Err(one);
        };

        let times = host.clock.now();
        let signed = presented.is_some();
        let Some(presented) = presented.or_else(|| host.gate.present_signing_key(call, times))
        else {
            return Err(one);
        };

        let line = LineRead {
            one,
            id,
            req: CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            model,
            omit_raw,
            snapshot,
        };
        if signed {
            return self.shared.enqueue_signed(line, times, Some(pending));
        }
        let job = LineReadJob {
            line,
            asked: times,
            times,
            restored_asked: None,
            pending: Some(pending.clone()),
        };
        self.shared.enqueue(job, PoolJob::Line).map_err(|job| {
            self.shared.wake_door_loop();
            job.line.one
        })
    }

    /// Dispatches a connection-bound ([`BoundKey`]) pure-read request onto the bounded read pool,
    /// returning a oneshot receiver for [`PureReadOutcome`] or `Err(req)` if offloading is
    /// disabled, the verb is ineligible, or the bounded queue is full.
    #[allow(clippy::result_large_err)]
    pub fn try_dispatch_bound(
        &self,
        bound: BoundKey,
        req: CallReq,
        clock: &dyn Clock,
    ) -> Result<mpsc::Receiver<PureReadOutcome>, CallReq> {
        if self.threads.is_empty() {
            return Err(req);
        }
        let snapshot = self.shared.slot.load();
        if !snapshot.view.is_offloadable_read(&req.verb) {
            return Err(req);
        }
        let (reply_tx, reply_rx) = mpsc::channel();
        let job = BoundReadJob {
            bound,
            req,
            times: clock.now(),
            snapshot,
            reply: reply_tx,
        };
        self.shared
            .enqueue(job, PoolJob::Bound)
            .map_err(|job| job.req)?;
        Ok(reply_rx)
    }

    /// Cleanly closes the queue to new submissions, drains every queued and in-flight worker job
    /// to completion, joins all worker threads, and hands any resulting fallbacks to `on_fallback`.
    pub(super) fn shutdown_draining(&mut self, mut on_fallback: impl FnMut(FallbackWork)) {
        {
            let mut queue = self
                .shared
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            queue.closed = true;
            self.shared.available.notify_all();
        }
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
        while let Some(fallback) = self.try_recv_fallback() {
            on_fallback(fallback);
        }
        self.log_metrics_if_changed();
    }
}

impl Drop for ReadPool {
    fn drop(&mut self) {
        if !self.threads.is_empty() {
            {
                let mut queue = self
                    .shared
                    .queue
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                queue.closed = true;
                self.shared.available.notify_all();
            }
            for handle in self.threads.drain(..) {
                let _ = handle.join();
            }
        }
    }
}

fn run_pool_thread(shared: Arc<PoolShared>) {
    loop {
        let job = {
            let mut queue = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if let Some(job) = queue.jobs.pop_front() {
                    shared
                        .metrics
                        .queue_depth
                        .store(queue.jobs.len() as u64, Ordering::Relaxed);
                    break Some(job);
                }
                if queue.closed {
                    break None;
                }
                queue = shared
                    .available
                    .wait(queue)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let Some(job) = job else {
            return;
        };
        shared.metrics.observe_active();
        match job {
            PoolJob::Line(job) => execute_line_job(&shared, job),
            PoolJob::DirectLine(job) => execute_direct_line_job(&shared, job),
            PoolJob::Bound(job) => execute_bound_job(job),
            PoolJob::Rpc(job) => execute_rpc_job(&shared, job),
            PoolJob::RpcBatch(job) => execute_rpc_batch_job(&shared, job),
        }
        shared.metrics.leave_active();
        shared.metrics.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

fn execute_direct_line_job(shared: &PoolShared, job: DirectLineReadJob) {
    // A Unix caller isn't authenticated by the connection. Losing the snapshot's
    // binding means the writer must try the original call, not close the stream.
    run_line_read(shared, job.line, None, None, |view, req| {
        match view.eval_pure_read_bound(&job.owner_bound, req, job.times) {
            PureReadOutcome::Refused {
                disconnect: true, ..
            } => PureReadOutcome::Fallback,
            outcome => outcome,
        }
    });
}

fn execute_line_job(shared: &PoolShared, job: LineReadJob) {
    run_line_read(
        shared,
        job.line,
        job.restored_asked,
        job.pending.as_ref(),
        |view, req| view.eval_pure_read(req, job.asked, job.times),
    );
}

fn run_line_read(
    shared: &PoolShared,
    mut job: LineRead,
    restored_asked: Option<(CallId, Times)>,
    pending: Option<&mpsc::Sender<()>>,
    eval: impl FnOnce(&GateReadView, CallReq) -> PureReadOutcome,
) {
    let answering = Instant::now();
    let rows_before = core_store::thread_rows_read();
    let called = job.req.verb.clone();
    let outcome = eval(&job.snapshot.view, job.req);
    let rows = core_store::thread_rows_read().saturating_sub(rows_before);
    DOOR_ROWS_READ.fetch_add(rows, Ordering::Relaxed);

    let answer = match outcome {
        PureReadOutcome::Done(answer) | PureReadOutcome::Refused { answer, .. } => answer,
        PureReadOutcome::Fallback => {
            shared.return_fallback(FallbackWork {
                one: job.one,
                restored_asked,
            });
            return;
        }
    };

    let formatted = format_call_answer(
        &shared.forms,
        &shared.linked,
        called.clone(),
        answer,
        job.model,
        job.omit_raw,
        Forms::output,
    );

    if let What::Line { ref mut meta, .. } = job.one.what {
        *meta = AnswerMeta {
            method: "call".into(),
            verbs: vec![log_name(Some(called.as_str()))],
            receipts: Vec::new(),
        };
        let reply = match formatted {
            Ok(value) => {
                meta.result(&value);
                result(job.id, value)
            }
            Err((code, message, data)) => {
                meta.receipts.push(data.as_ref().and_then(LogReceipt::of));
                error(job.id, code, &message, data)
            }
        };
        if shared.trace {
            eprintln!(
                "host.line: {} {} {} call {} read_pool=1 took={}us waited={}us rows={rows}",
                unix_ms(),
                answering.elapsed().as_millis(),
                answering.duration_since(job.one.came).as_millis(),
                called.as_str(),
                answering.elapsed().as_micros(),
                answering.duration_since(job.one.came).as_micros(),
            );
            eprintln!("host.linerows: call {} {rows}", called.as_str());
        }
        job.one.answer_with(reply, Ends::Nothing, pending);
    }
}

fn execute_bound_job(job: BoundReadJob) {
    let rows_before = core_store::thread_rows_read();
    let outcome = job
        .snapshot
        .view
        .eval_pure_read_bound(&job.bound, job.req, job.times);
    let rows = core_store::thread_rows_read().saturating_sub(rows_before);
    DOOR_ROWS_READ.fetch_add(rows, Ordering::Relaxed);
    let _ = job.reply.send(outcome);
}

fn eval_rpc(
    shared: &PoolShared,
    snapshot: &ReadPoolSnapshot,
    call: &Call,
    times: Times,
) -> Option<(Result<Value, ws_rpc::NotDone>, bool)> {
    let req = call.bound_req(&shared.place_from_input);
    let (answer, disconnect) = match snapshot.view.eval_pure_read_bound(&call.key, req, times) {
        PureReadOutcome::Done(answer) => (answer, false),
        PureReadOutcome::Refused { answer, disconnect } => (answer, disconnect),
        PureReadOutcome::Fallback => return None,
    };
    let value = format_call_answer(
        &shared.forms,
        &shared.linked,
        call.verb().clone(),
        answer,
        false,
        call.omit_raw,
        Forms::rpc_result_value,
    );
    Some((value, disconnect))
}

fn measured_rpc<T>(
    shared: &PoolShared,
    came: Instant,
    method: &str,
    verbs: impl FnOnce() -> String,
    run: impl FnOnce() -> T,
) -> T {
    let answering = Instant::now();
    let rows_before = core_store::thread_rows_read();
    let outcome = run();
    let rows = core_store::thread_rows_read().saturating_sub(rows_before);
    DOOR_ROWS_READ.fetch_add(rows, Ordering::Relaxed);
    if shared.trace {
        let verb = verbs();
        let waited = answering.duration_since(came);
        let took = answering.elapsed();
        eprintln!(
            "host.line: {} {} {} {method} {verb} read_pool=1 took={}us waited={}us rows={rows}",
            unix_ms(),
            took.as_millis(),
            waited.as_millis(),
            took.as_micros(),
            waited.as_micros(),
        );
        eprintln!("host.linerows: {method} {verb} {rows}");
    }
    outcome
}

fn execute_rpc_job(shared: &PoolShared, job: RpcReadJob) {
    let outcome = measured_rpc(
        shared,
        job.came,
        ws_rpc::METHOD,
        || job.request.verb().to_string(),
        || eval_rpc(shared, &job.snapshot, &job.request, job.times),
    );
    let Some((value, disconnect)) = outcome else {
        return job.fallback(shared, What::Rpc);
    };
    let bytes = ws_rpc::line(value).into_bytes();
    let _ = (job.complete)(if disconnect {
        ws::Answer::last(bytes)
    } else {
        bytes.into()
    });
}

fn execute_rpc_batch_job(shared: &PoolShared, job: RpcBatchReadJob) {
    let batch = &job.request;
    let outcome = measured_rpc(
        shared,
        job.came,
        ws_rpc::METHOD_BATCH,
        || batch.verbs(),
        || {
            let mut results = Vec::with_capacity(batch.calls.len());
            let mut aborted = false;
            for item in &batch.calls {
                let ParsedBatchCall::Ready(call) = item else {
                    return None;
                };
                let (value, disconnect) = eval_rpc(shared, &job.snapshot, call, job.times)?;
                results.push(ws_rpc::rpc_item_value(value));
                if disconnect {
                    aborted = true;
                    break;
                }
            }
            Some((
                ws_rpc::batch_payload(job.snapshot.seq, results, Vec::new(), aborted),
                aborted,
            ))
        },
    );
    let Some((bytes, aborted)) = outcome else {
        // Nothing has been sent or taken out of the batch. Retry all items on the writer.
        return job.fallback(shared, What::RpcBatch);
    };
    let _ = (job.complete)(if aborted {
        ws::Answer::last(bytes)
    } else {
        bytes.into()
    });
}

fn format_call_answer(
    forms: &Forms,
    linked: &[Declaration],
    called: Name,
    answer: CallAnswer,
    model: bool,
    omit_raw: bool,
    output_of: fn(&Forms, &Name, &[u8]) -> Option<Value>,
) -> Result<Value, (i64, String, Option<Value>)> {
    let projected = match &answer {
        CallAnswer::Done { output, .. } if model => forms.typed_model_output(&called, output),
        _ => None,
    };
    let mut result = match answer {
        CallAnswer::Done { output, receipt } => {
            let partial = receipt.partial;
            let mut map = serde_json::Map::new();
            map.insert("answer".into(), "done".into());
            map.insert(
                "output".into(),
                output_of(forms, &called, &output).unwrap_or(Value::Null),
            );
            if !omit_raw {
                map.insert("output_raw".into(), core_base::hex::encode(&output).into());
            }
            if partial {
                map.insert("partial".into(), Value::Bool(true));
            }
            map.insert(
                "receipt".into(),
                serde_json::to_value(receipt).unwrap_or(Value::Null),
            );
            Ok(Value::Object(map))
        }
        CallAnswer::Held { held, receipt } => Ok(json!({
            "answer": "held",
            "held": serde_json::to_value(held).unwrap_or(Value::Null),
            "receipt": serde_json::to_value(receipt).unwrap_or(Value::Null),
        })),
        CallAnswer::Refused { refusal, receipt } => Err(refused_call_for_declared(
            &called,
            refusal,
            receipt,
            |key| key_admitted_by_known_decl(linked, &called, key),
        )),
    }?;
    if let Some(value) = projected {
        result["model_output"] = value;
    }
    Ok(result)
}

fn key_admitted_by_known_decl(linked: &[Declaration], called: &Name, key: &Name) -> bool {
    if let Some(decl) = linked
        .iter()
        .find(|d| d.verbs.iter().any(|v| v.name == *called))
    {
        return decl.keys.iter().any(|k| k.name == *key);
    }
    if let Ok(core) = core_gate::tables::core_decl()
        && core.verbs.iter().any(|v| v.name == *called)
    {
        return core.keys.iter().any(|k| k.name == *key);
    }
    true
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::Opening;
    use core_gate::core_body::part_a::memory::{
        KindSelection, PUT_RECORD, PutRecordInput, READ_BY_KIND, SeenRow,
    };
    use core_gate::core_body::part_b::vault as vault_verbs;
    use core_pack_api::ActInput;
    use core_people::Presented;
    use core_rows::scope::Moment;
    use core_rows::store::RowKey;
    use core_rows::time::StepObserver;
    use core_secret::Signature;
    use proofs_host::Machine;
    use proofs_host::program::wait_for;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::sync::Barrier;
    use std::time::Duration;

    // Use the shared machine's directories and clock with the Host under test.
    fn opening(machine: &Machine) -> Opening {
        let shared = machine.opening();
        let mut opening = Opening::on_this_machine(machine.data(), machine.keys());
        opening.first_person = shared.first_person;
        opening.clock = shared.clock;
        opening
    }

    pub(in crate::door) fn bound_machine(machine: &Machine) -> (Host, BoundKey) {
        let host = Host::open(opening(machine)).unwrap();
        machine.at(1_100);
        let call = CallId::of(&[b"door read admission"]);
        let now = host.clock.now();
        let proof = host.gate.present_signing_key(call, now).unwrap();
        let bound = host.gate.bind_key(call, &proof, now).unwrap();
        (host, bound)
    }

    pub(in crate::door) fn with_pool(
        host: &Host,
    ) -> (ReadPool, ws_rpc::Route, mpsc::Receiver<Asked>) {
        pool_with_capacity(host, 8)
    }

    fn pool_with_capacity(
        host: &Host,
        capacity: usize,
    ) -> (ReadPool, ws_rpc::Route, mpsc::Receiver<Asked>) {
        let (send, asked) = mpsc::channel();
        let waiting = Arc::default();
        let pool = ReadPool::start(
            ReadPoolConfig::bounded(2, capacity),
            host.gate.read_view(),
            host,
            host.linked.clone(),
            send.clone(),
            Arc::clone(&waiting),
            Arc::default(),
            false,
        );
        let route =
            ws_rpc::Route::new(send, waiting, host.forms.clone()).with_read_pool(pool.handle());
        (pool, route, asked)
    }

    pub(in crate::door) fn put_record(name: &str) -> Value {
        let record = PutRecordInput {
            kind: Name::new("memory.record"),
            text: "A note from the WebSocket".into(),
            fields: Default::default(),
            source: core_rows::memory::Source::UserStated,
            level: 0,
            written_from: Vec::new(),
            origin: name.as_bytes().to_vec(),
            occurred: None,
        };
        json!({"verb": PUT_RECORD.as_str(), "args": record, "call": name})
    }

    pub(in crate::door) fn records(name: &str) -> Value {
        let selection = KindSelection {
            kind: Name::new("memory.record"),
            limit: 0,
        };
        json!({"verb": READ_BY_KIND.as_str(), "args": selection, "call": name})
    }

    const UNIX_WAIT: Duration = Duration::from_secs(10);

    struct UnixPeer(BufReader<UnixStream>);

    impl UnixPeer {
        fn new(stream: UnixStream) -> Self {
            stream.set_read_timeout(Some(UNIX_WAIT)).unwrap();
            Self(BufReader::new(stream))
        }

        fn send(&mut self, line: &str) {
            writeln!(self.0.get_mut(), "{line}").unwrap();
        }

        fn reply(&mut self) -> Value {
            let mut answer = String::new();
            self.0.read_line(&mut answer).unwrap();
            serde_json::from_str(&answer).unwrap()
        }

        fn call(&mut self, params: Value) -> Value {
            self.send(&call_line(params));
            proofs_host::program::output(self.reply())
        }
    }

    fn call_line(params: Value) -> String {
        json!({"jsonrpc":"2.0", "id":1, "method":"call", "params":params}).to_string()
    }

    fn unix_pair(
        pool: &ReadPool,
        side: Side,
        observer: Option<Arc<StepObserver>>,
    ) -> (UnixPeer, JoinHandle<()>) {
        let (peer, wire) = UnixStream::pair().unwrap();
        let talk = Arc::new(crate::door::Talks::default()).take(wire);
        let handle = pool.handle();
        let send = pool.shared.wake_tx.clone();
        let waiting = pool.shared.waiting.clone();
        let served = std::thread::spawn(move || {
            crate::door::conversation(
                &talk,
                side,
                send,
                None,
                waiting,
                unix_ms(),
                &mut None,
                observer.as_deref(),
                Some(handle),
            );
        });
        (UnixPeer::new(peer), served)
    }

    fn assert_line(one: &Asked, side: Side, sent: &str) {
        let What::Line { line, side: at, .. } = &one.what else {
            panic!("expected the original Unix line")
        };
        assert_eq!(*at, side);
        assert_eq!(line, sent);
    }

    fn caller(host: &Host) -> core_secret::PurposeSigner {
        host.gate
            .keystore
            .signer_for(
                &host.gate.signing_key.unwrap(),
                core_people::proof::PURPOSE_CALLER_PROOF,
            )
            .unwrap()
    }

    fn signed_read(signer: &core_secret::PurposeSigner, name: &str, reply: &Value) -> Value {
        let challenge: core_people::Challenge = proofs_host::program::read(&reply["challenge"]);
        let message = challenge.message();
        assert_eq!(reply["message"], core_base::hex::encode(&message));
        let mut params = records(name);
        params["as"] = json!({"key": signer.public(), "signature": signer.sign(&message)});
        params
    }

    fn challenge_line(params: Value) -> String {
        json!({"jsonrpc":"2.0", "id":2, "method":"challenge", "params":params}).to_string()
    }

    #[test]
    fn seats_challenge_and_signed_read_finish_while_the_writer_is_blocked() {
        let machine = Machine::new();
        let (mut host, _) = bound_machine(&machine);
        let signer = caller(&host);
        let door = machine.keys().join("door");
        let seats = machine.keys().join("seats");
        let (at_write, entered) = mpsc::channel();
        let (resume, blocked) = mpsc::channel();
        let (owner_path, seats_path) = (door.clone(), seats.clone());
        let arm = Arc::new(AtomicBool::new(false));
        let armed = arm.clone();
        let serving = std::thread::spawn(move || {
            // Only the Owners socket is profiled. Skip its connection's Queue
            // marks and stop at Parse in take_up on the writer itself.
            let writer = std::thread::current().id();
            let latch = Mutex::new(blocked);
            host.steps = Some(Arc::new(StepObserver::new(Arc::new(move || {
                if armed.load(Ordering::Acquire)
                    && std::thread::current().id() == writer
                    && armed.swap(false, Ordering::AcqRel)
                {
                    at_write.send(()).unwrap();
                    latch.lock().unwrap().recv().unwrap();
                }
                0
            }))));
            host.serve_with_seats(&owner_path, Some(&seats_path))
        });
        let mut owner = UnixPeer::new(wait_for("owner door", || UnixStream::connect(&door).ok()));
        owner.send(r#"{"id":0,"method":"status"}"#);
        assert!(owner.reply()["result"].is_object());
        arm.store(true, Ordering::Release);
        owner.send(&call_line(put_record("blocked write")));
        entered.recv_timeout(UNIX_WAIT).unwrap();
        let mut peer = UnixPeer::new(UnixStream::connect(seats).unwrap());
        peer.send(&challenge_line(json!({"call":"beside write"})));
        let params = signed_read(&signer, "beside write", &peer.reply()["result"]);
        machine.later(1);
        assert_eq!(peer.call(params), json!([]));
        resume.send(()).unwrap();
        assert_eq!(owner.reply()["result"]["answer"], "done");
        owner.send(r#"{"id":3,"method":"stop"}"#);
        assert_eq!(owner.reply()["result"]["stopping"], true);
        serving.join().unwrap().unwrap();
    }

    #[test]
    fn listed_challenges_are_shared_and_signed_reads_consume_them_once() {
        let machine = Machine::new();
        let (mut host, _) = bound_machine(&machine);
        let (pool, _, asked) = with_pool(&host);
        let signer = caller(&host);
        let (mut owner, owners) = unix_pair(&pool, Side::Owners, None);
        let (mut seat, seats) = unix_pair(&pool, Side::Seats, None);
        owner.send(&challenge_line(json!({"calls":["first", "second"]})));
        let reply = owner.reply();
        let list = &reply["result"]["challenges"];
        owner.call(signed_read(&signer, "first", &list[0]));
        let params = signed_read(&signer, "second", &list[1]);
        seat.call(params.clone());
        assert_eq!(pool.metrics().dispatched, 2);
        assert!(host.asked.is_empty());

        // Replay in the same clock tick. Neither offload path may substitute now.
        let line = call_line(params);
        seat.send(&line);
        let one = asked.recv_timeout(UNIX_WAIT).unwrap();
        assert_line(&one, Side::Seats, &line);
        let (pending, _) = mpsc::channel();
        let one = pool.try_offload(&mut host, one, &pending).unwrap_err();
        host.take_up(one, false, &pending, None, None, None, Some(&pool));
        assert_eq!(
            proofs_host::program::word(&seat.reply()),
            "people.bad_proof"
        );
        drop((owner, seat));
        owners.join().unwrap();
        seats.join().unwrap();
    }

    #[test]
    fn signed_seats_fallback_and_backpressure_keep_the_original_proofs() {
        let machine = Machine::new();
        let (mut host, _) = bound_machine(&machine);
        let (pool, _, asked) = pool_with_capacity(&host, 1);
        let signer = caller(&host);
        let (mut seat, served) = unix_pair(&pool, Side::Seats, None);
        seat.send(&challenge_line(json!({"calls":["refused", "full"]})));
        let reply = seat.reply();
        let list = &reply["result"]["challenges"];
        let mut params = signed_read(&signer, "refused", &list[0]);
        // The body refuses after proof: only the writer may commit the receipt.
        params["args"]["kind"] = "memory.unknown".into();
        let refused = call_line(params);
        machine.later(1);
        seat.send(&refused);
        assert!(matches!(
            asked.recv_timeout(UNIX_WAIT).unwrap().what,
            What::PeerWake
        ));
        let (pending, _) = mpsc::channel();

        // Until the writer takes that fallback back, the only queue slot is full.
        let (mut other, second) = unix_pair(&pool, Side::Seats, None);
        let full = call_line(signed_read(&signer, "full", &list[1]));
        other.send(&full);
        let one = asked.recv_timeout(UNIX_WAIT).unwrap();
        assert_line(&one, Side::Seats, &full);
        assert_eq!(pool.metrics().inline_fallback, 2);
        host.take_up(one, false, &pending, None, None, None, Some(&pool));
        assert_eq!(other.reply()["result"]["answer"], "done");

        // A new issuance for that name must neither overwrite the returned proof
        // nor be spent by it.
        let call = CallId::of(&[b"refused"]);
        host.challenge(call);
        let mut lines = crate::door::DoorQueue {
            asked: &asked,
            pending: &pending,
            deferred: VecDeque::new(),
        };
        let one = lines.next_fallback(&mut host, &pool).unwrap();
        assert_line(&one, Side::Seats, &refused);
        host.take_up(one, false, &pending, None, None, None, Some(&pool));
        let answer = seat.reply();
        assert_eq!(proofs_host::program::word(&answer), "gate.unknown_kind");
        assert!(answer["error"]["data"]["receipt"].is_object());
        assert_eq!(host.asked.remove(&call), Some(host.clock.now()));
        assert!(host.asked.is_empty());
        drop((other, seat));
        second.join().unwrap();
        served.join().unwrap();
    }

    #[test]
    fn malformed_or_stopping_challenges_are_left_wholly_to_the_writer() {
        let machine = Machine::new();
        let (mut host, _) = bound_machine(&machine);
        let (pool, _, asked) = with_pool(&host);
        let (mut seat, served) = unix_pair(&pool, Side::Seats, None);
        let (pending, _) = mpsc::channel();
        let bad = challenge_line(json!({"calls":["prefix", 3]}));
        seat.send(&bad);
        let one = asked.recv_timeout(UNIX_WAIT).unwrap();
        assert_line(&one, Side::Seats, &bad);
        assert!(host.asked.is_empty());
        host.take_up(one, false, &pending, None, None, None, Some(&pool));
        assert_eq!(seat.reply()["error"]["code"], -32602);

        host.stopping.store(true, Ordering::Release);
        host.asked_behind_stop = Some(Vec::new());
        let late = challenge_line(json!({"call":"late"}));
        seat.send(&late);
        let one = asked.recv_timeout(UNIX_WAIT).unwrap();
        assert_line(&one, Side::Seats, &late);
        host.take_up(one, false, &pending, None, None, None, None);
        let reply = seat.reply();
        let call = CallId::of(&[b"late"]);
        assert_eq!(reply["result"]["call"], json!(call));
        assert_eq!(host.asked_behind_stop.as_ref().unwrap()[0].0, call);
        drop(seat);
        served.join().unwrap();
    }

    #[test]
    fn unix_direct_read_pool_bypasses_writer_loop_and_waiting_flag() {
        let machine = Machine::new();
        let host = Host::open(opening(&machine)).unwrap();
        let (pool, _, asked) = with_pool(&host);
        // At the exact opening time the replay window refuses a bind. Retry without a write.
        assert!(pool.shared.slot.load().owner_bound.is_none());
        machine.at(1_100);
        pool.sync_view(&host.gate);
        let (mut peer, served) = unix_pair(&pool, Side::Owners, None);
        peer.call(records("writer is busy"));
        assert!(pool.metrics().dispatched >= 1);
        assert!(matches!(asked.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert!(!pool.shared.waiting.load(Ordering::SeqCst));
        drop(peer);
        served.join().unwrap();
    }

    #[test]
    fn unix_direct_read_cannot_postdate_a_newer_view_and_miss_its_write() {
        // Hold the next clock sample until a write has been published. A worker
        // stamping an already queued snapshot would now report a late miss.
        struct ReadClock {
            clock: Arc<dyn Clock + Send + Sync>,
            reached: mpsc::Sender<()>,
            resume: Mutex<Option<mpsc::Receiver<()>>>,
        }
        impl Clock for ReadClock {
            fn now(&self) -> Times {
                let resume = self.resume.lock().unwrap().take();
                if let Some(resume) = resume {
                    self.reached.send(()).unwrap();
                    resume.recv_timeout(UNIX_WAIT).unwrap();
                }
                self.clock.now()
            }
        }

        let machine = Machine::new();
        let (mut host, _) = bound_machine(&machine);
        let (reached, at_clock) = mpsc::channel();
        let clock = Arc::new(ReadClock {
            clock: host.clock.clone(),
            reached,
            resume: Mutex::new(None),
        });
        host.clock = clock.clone();
        let (pool, _, _asked) = with_pool(&host);
        let (mut peer, served) = unix_pair(&pool, Side::Owners, None);
        let (resume, paused) = mpsc::channel();
        *clock.resume.lock().unwrap() = Some(paused);
        peer.send(&call_line(records("across publication")));
        at_clock.recv_timeout(UNIX_WAIT).unwrap();

        machine.later(1);
        let (_, put) = line_call(&call_line(put_record("published"))).unwrap();
        let written = host.door_call(put, Side::Owners).unwrap();
        pool.sync_view(&host.gate);
        machine.later(1);
        resume.send(()).unwrap();

        let reply = peer.reply();
        assert_eq!(reply["result"]["receipt"]["at"], machine.now());
        let rows = proofs_host::program::output(reply);
        proofs_host::shows!(rows, [{"key": written["output"]}]);
        drop(peer);
        served.join().unwrap();
    }

    #[test]
    fn unix_direct_reads_defer_to_the_writer_until_receive_is_published() {
        let machine = Machine::new();
        let (mut host, _) = bound_machine(&machine);
        let (pool, _, _asked) = with_pool(&host);
        let (wire, _peer) = UnixStream::pair().unwrap();
        let stream = Arc::new(wire);
        let handle = pool.handle();
        let submit =
            |line| handle.try_offload_owner_line(line, Side::Owners, &stream, Instant::now());
        let line = call_line(records("during receive"));
        let written = pool.publish_receive(&mut host, |host| {
            assert_eq!(submit(line.clone()).unwrap_err(), line);
            let (_, put) = line_call(&call_line(put_record("incoming"))).unwrap();
            host.door_call(put, Side::Owners).unwrap()
        });
        let answer = submit(line).unwrap().recv_timeout(UNIX_WAIT).unwrap();
        let rows = proofs_host::program::output(serde_json::from_str(&answer.line).unwrap());
        proofs_host::shows!(rows, [{"key": written["output"]}]);
    }

    #[test]
    fn unix_direct_read_pool_seats_side_never_uses_owner_bound() {
        let machine = Machine::new();
        let (mut host, _) = bound_machine(&machine);
        let (pool, _, asked) = with_pool(&host);
        assert!(pool.shared.slot.load().owner_bound.is_some());
        let (mut peer, served) = unix_pair(&pool, Side::Seats, None);
        let line = call_line(records("no proof"));
        peer.send(&line);
        let one = wait_for("Seats request at writer", || asked.try_recv().ok());
        assert_line(&one, Side::Seats, &line);
        assert_eq!(pool.metrics().dispatched, 0);
        let (pending, _) = mpsc::channel();
        host.take_up(one, false, &pending, None, None, None, Some(&pool));
        assert_eq!(
            peer.reply()["error"]["data"]["word"],
            crate::door::NOT_THE_OWNERS_SIDE
        );
        drop(peer);
        served.join().unwrap();
    }

    #[test]
    fn unix_direct_read_pool_fallback_on_disconnect_and_privileged_and_backpressure() {
        let machine = Machine::new();
        let (mut host, _) = bound_machine(&machine);
        let (pool, _, asked) = pool_with_capacity(&host, 1);
        let (pending, _) = mpsc::channel();
        let observer = Arc::new(StepObserver::new(Arc::new(|| 0)));
        let (mut peer, served) = unix_pair(&pool, Side::Owners, Some(observer.clone()));
        let mut taken = records("taken");
        taken["taken"] = true.into();
        let call = CallId::of(&[b"proved"]);
        let proof = host
            .gate
            .present_signing_key(call, host.clock.now())
            .unwrap();
        let Presented::Key { key, signature } = proof else {
            panic!("expected a key proof")
        };
        let mut proved = records("proved");
        proved["as"] = json!({"key": key, "signature": signature});
        let privileged = json!({
            "verb":vault_verbs::RECEIPTS.as_str(),
            "args":vault_verbs::ReceiptsAsk { from: Moment(0), to: Moment(u64::MAX), after: None }
        });
        for (line, profile) in [
            (call_line(records("profiled")), true),
            (call_line(privileged), false),
            (call_line(json!({"verb":"memory.record.put"})), false),
            (call_line(put_record("write")), false),
            (call_line(taken), false),
            (call_line(proved), false),
            (format!("  [{}]", call_line(records("batch"))), false),
        ] {
            observer.switch(profile, None);
            peer.send(&line);
            let one = asked.recv_timeout(UNIX_WAIT).unwrap();
            assert_line(&one, Side::Owners, &line);
            assert_eq!(one.steps.is_some(), profile);
            assert_eq!(pool.metrics().dispatched, 0);
            host.take_up(one, false, &pending, None, None, None, Some(&pool));
            peer.reply();
        }

        // Repeating a completed read requires writer judgement. Leave it on the return
        // channel: it occupies the only queue slot until the writer takes it back.
        peer.call(records("repeat"));
        let repeat = call_line(records("repeat"));
        peer.send(&repeat);
        assert!(matches!(
            asked.recv_timeout(UNIX_WAIT).unwrap().what,
            What::PeerWake
        ));
        let before = pool.metrics();
        assert_eq!(before.dispatched, 2);
        let (mut other, second) = unix_pair(&pool, Side::Owners, None);
        let full = call_line(records("full"));
        other.send(&full);
        let one = asked.recv_timeout(UNIX_WAIT).unwrap();
        assert_line(&one, Side::Owners, &full);
        assert_eq!(pool.metrics().inline_fallback, before.inline_fallback + 1);
        assert_eq!(pool.metrics().dispatched, before.dispatched);
        host.take_up(one, false, &pending, None, None, None, Some(&pool));
        assert_eq!(other.reply()["result"]["answer"], "done");
        drop(other);
        second.join().unwrap();

        let fallback = pool.try_recv_fallback().unwrap();
        assert!(fallback.restored_asked.is_none());
        assert_line(&fallback.one, Side::Owners, &repeat);
        host.take_up(fallback.one, false, &pending, None, None, None, Some(&pool));
        assert_eq!(peer.reply()["result"]["answer"], "done");

        // A key bound at another open fails live standing with disconnect=true.
        // It is the pool's binding that failed, not the Unix client's connection.
        let foreign = Machine::new();
        let (_, stale) = bound_machine(&foreign);
        pool.shared
            .slot
            .publish_with_owner(host.gate.read_view(), Some(stale));
        let retry = call_line(records("stale binding"));
        peer.send(&retry);
        let fallback = wait_for("stale key returned to writer", || pool.try_recv_fallback());
        assert!(fallback.restored_asked.is_none());
        assert_line(&fallback.one, Side::Owners, &retry);
        host.take_up(fallback.one, false, &pending, None, None, None, Some(&pool));
        assert_eq!(peer.reply()["result"]["answer"], "done");
        drop(peer);
        served.join().unwrap();
    }

    #[test]
    fn unix_direct_read_pool_preserves_same_connection_linearizability_under_load() {
        for stop in ["stop", "stop_if_idle"] {
            let machine = Machine::new();
            let mut host = Host::open(opening(&machine)).unwrap();
            machine.at(1_100);
            let door = machine.keys().join("door");
            let at = door.clone();
            let serving = std::thread::spawn(move || host.serve(&at));
            let stream = wait_for("Unix door", || UnixStream::connect(&door).ok());
            let mut writer = UnixPeer::new(stream);
            let start = Barrier::new(4);
            std::thread::scope(|scope| {
                for reader in 0..3 {
                    let mut peer = UnixPeer::new(UnixStream::connect(&door).unwrap());
                    let start = &start;
                    scope.spawn(move || {
                        start.wait();
                        for i in 0..12 {
                            peer.call(records(&format!("beside-{reader}-{i}")));
                        }
                    });
                }
                start.wait();
                for i in 0..8 {
                    let mut put = put_record(&format!("write-{i}"));
                    put["args"]["text"] = format!("written-{i}").into();
                    let key = writer.call(put);
                    let rows = writer.call(records(&format!("after-{i}")));
                    assert!(!key.is_null());
                    assert!(
                        rows.as_array().unwrap().iter().any(|row| row["key"] == key),
                        "same-connection read missed {key}"
                    );
                }
            });
            wait_for("door to accept stop", || {
                writer.send(&json!({"jsonrpc":"2.0", "id":2, "method":stop}).to_string());
                let reply = writer.reply();
                let stopping = reply["result"]["stopping"].as_bool().unwrap();
                assert!(stopping || stop == "stop_if_idle", "{reply}");
                stopping.then_some(())
            });
            wait_for("read pool to drain", || serving.is_finished().then_some(()));
            serving.join().unwrap().unwrap();
            // A replacement engine can open the store before the stop caller hangs up.
            Host::open(opening(&machine)).expect("idle client retained the old store");
            drop(writer);
        }
    }

    #[test]
    fn door_drains_and_offloads_waiting_reads_before_fallback_and_after_whole_tick_budget() {
        use crate::door::{DoorQueue, WHOLE_TICK_AT_LEAST};

        let machine = Machine::new();
        let (mut host, _) = bound_machine(&machine);
        let (pool, route, asked) = with_pool(&host);
        let (pending, _) = mpsc::channel();
        let mut lines = DoorQueue {
            asked: &asked,
            pending: &pending,
            deferred: VecDeque::new(),
        };
        let line = |params: Value| Asked {
            what: What::Line {
                line: json!({"id":1,"method":"call","params":params}).to_string(),
                side: Side::Owners,
                meta: AnswerMeta::default(),
            },
            reply: Reply::None,
            came: Instant::now(),
            steps: None,
            items: Vec::new(),
        };
        route.queue.send(line(records("before fallback"))).unwrap();
        pool.shared.return_fallback(FallbackWork {
            one: line(records("returned")),
            restored_asked: None,
        });
        let fallback = lines.next_fallback(&mut host, &pool).unwrap();
        assert_eq!(pool.metrics().dispatched, 1);
        assert!(matches!(
            lines.deferred.pop_front().unwrap().what,
            What::PeerWake
        ));
        host.take_up(fallback, false, &pending, None, None, None, Some(&pool));

        let expired = Instant::now() - WHOLE_TICK_AT_LEAST;
        route.queue.send(line(records("after budget"))).unwrap();
        route.queue.send(line(put_record("first write"))).unwrap();
        route.queue.send(line(put_record("second write"))).unwrap();
        route.queue.send(line(records("after writes"))).unwrap();
        assert!(
            lines
                .next_after_line(&mut host, &pool, false, expired)
                .is_none()
        );
        assert_eq!(pool.metrics().dispatched, 2);
        for name in ["first write", "second write"] {
            lines.drain_waiting_reads(&mut host, &pool);
            let one = lines
                .next_after_line(&mut host, &pool, true, expired)
                .unwrap();
            lines.before_inline(&mut host, &pool, &one);
            assert!(matches!(&one.what, What::Line { line, .. } if line.contains(name)));
            assert_eq!(pool.metrics().dispatched, 2);
            host.take_up(one, false, &pending, None, None, None, Some(&pool));
        }
        lines.drain_waiting_reads(&mut host, &pool);
        assert_eq!(pool.metrics().dispatched, 3);
    }

    #[test]
    fn snapshot_slot_publishes_monotonically_without_blocking_concurrent_readers() {
        let machine = Machine::new();
        let host = Host::open(opening(&machine)).unwrap();
        let slot = Arc::new(SnapshotSlot::new(host.gate.read_view()));
        let done = Arc::new(AtomicBool::new(false));
        let barrier = Arc::new(Barrier::new(5));

        let mut handles = Vec::new();
        for _ in 0..4 {
            let slot = Arc::clone(&slot);
            let done = Arc::clone(&done);
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                let mut prev = 0u64;
                let mut loads = 0u64;
                while loads == 0 || !done.load(Ordering::Acquire) {
                    let snap = slot.load();
                    assert!(snap.epoch >= prev, "published epoch must be monotonic");
                    prev = snap.epoch;
                    loads += 1;
                }
                loads
            }));
        }

        barrier.wait();
        for _ in 0..200 {
            slot.publish(host.gate.read_view());
        }
        done.store(true, Ordering::Release);

        for h in handles {
            assert!(h.join().unwrap() > 0);
        }
        assert_eq!(slot.epoch(), 201);
    }

    #[test]
    fn bound_read_dispatch_executes_concurrently_and_enforces_queue_backpressure() {
        // Hold the first four reads at the first look at their deadline. This fills the
        // queue deterministically even on a machine with only one runnable CPU.
        struct Pause {
            entered: mpsc::Sender<()>,
            resume: Mutex<()>,
        }
        impl core_gate::types::SteadyClock for Pause {
            fn micros(&self) -> u64 {
                if self.resume.try_lock().is_err() {
                    let _ = self.entered.send(());
                    drop(self.resume.lock().unwrap_or_else(PoisonError::into_inner));
                }
                0
            }
        }
        let (entered, arrivals) = mpsc::channel();
        let pause = Arc::new(Pause {
            entered,
            resume: Mutex::new(()),
        });
        let machine = Machine::new();
        let mut args = opening(&machine);
        args.ports.steady = Some(pause.clone());
        let host = Host::open(args).unwrap();
        machine.at(1_100);
        let bind_call = CallId::of(&[b"read-pool-bind"]);
        let now = host.clock.now();
        let presented = host.gate.present_signing_key(bind_call, now).unwrap();
        let bound = host.gate.bind_key(bind_call, &presented, now).unwrap();

        let (wake_tx, _wake_rx) = mpsc::channel();
        let mut pool = ReadPool::start(
            ReadPoolConfig::bounded(4, 20),
            host.gate.read_view(),
            host.forms.clone(),
            host.linked.clone(),
            wake_tx,
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
            false,
        );

        let unsigned = Signature::from_stored(&[0]).unwrap();

        // Privileged ActPowerDescriptor verbs (such as `vault.receipts`) must not offload.
        let receipts_req = CallReq {
            call: CallId::of(&[b"bound-read-privileged-receipts"]),
            verb: vault_verbs::RECEIPTS,
            input: ActInput {
                args: postcard::to_allocvec(&vault_verbs::ReceiptsAsk {
                    from: Moment(0),
                    to: Moment(u64::MAX),
                    after: None,
                })
                .unwrap(),
                ..ActInput::default()
            }
            .encode(),
            presented: Presented::Key {
                key: bound.key(),
                signature: unsigned.clone(),
            },
            for_whom: None,
            place: core_vault::log::log_place(),
        };
        assert!(
            pool.try_dispatch_bound(bound.clone(), receipts_req, host.clock.as_ref())
                .is_err(),
            "privileged ActPowerDescriptor verb must fall back and not offload"
        );
        assert_eq!(pool.metrics().dispatched, 0);

        let ask = KindSelection {
            kind: Name::new("memory.record"),
            limit: 0,
        };
        let input = ActInput {
            args: postcard::to_allocvec(&ask).unwrap(),
            deadline_ms: Some(1_000),
            ..ActInput::default()
        }
        .encode();

        let mut receivers = Vec::new();
        let paused = pause.resume.lock().unwrap();
        for i in 0..=24u64 {
            if i == 4 {
                for _ in 0..4 {
                    arrivals.recv_timeout(Duration::from_secs(5)).unwrap();
                }
            }
            let req = CallReq {
                call: CallId::of(&[b"bound-read", &i.to_le_bytes()]),
                verb: READ_BY_KIND,
                input: input.clone(),
                presented: Presented::Key {
                    key: bound.key(),
                    signature: unsigned.clone(),
                },
                for_whom: None,
                place: core_vault::log::log_place(),
            };
            let result = pool.try_dispatch_bound(bound.clone(), req, host.clock.as_ref());
            if i == 24 {
                assert!(result.is_err(), "the full queue must apply backpressure");
            } else {
                receivers.push(result.expect("pure read dispatches to read pool"));
            }
        }
        assert_eq!(pool.metrics().queue_depth, 20);
        drop(paused);

        for rx in receivers {
            let outcome = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(matches!(
                outcome,
                PureReadOutcome::Done(CallAnswer::Done { .. })
            ));
        }

        let m = pool.metrics();
        assert_eq!(m.dispatched, 24);
        assert_eq!(m.peak_concurrency, 4);
        assert_eq!(m.inline_fallback, 1);
        pool.shutdown_draining(|_| {});
        assert!(pool.is_idle());
    }

    #[test]
    fn door_serve_executes_concurrent_reads_beside_writes_and_preserves_linearizability() {
        let machine = Machine::new();
        let mut host = Host::open(opening(&machine)).unwrap();
        machine.at(1_100);
        let initial_view = host.gate.read_view();
        assert!(initial_view.is_offloadable_read(&READ_BY_KIND));
        assert!(!initial_view.is_offloadable_read(&vault_verbs::RECEIPTS));
        let door = machine.keys().join("door");
        let door_at = door.clone();
        let serving = std::thread::spawn(move || host.serve(&door_at));

        let open_by = Instant::now() + Duration::from_secs(10);
        while UnixStream::connect(&door).is_err() {
            assert!(Instant::now() < open_by, "door did not open in time");
            std::thread::sleep(Duration::from_millis(10));
        }

        let ask = |at: &Path, method: &str, params: Value| -> Value {
            let mut stream = UnixStream::connect(at).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            writeln!(
                stream,
                "{}",
                json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
            )
            .unwrap();
            stream.flush().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(!line.is_empty(), "{method} received empty reply");
            serde_json::from_str(&line).unwrap()
        };

        let read_by_kind_args = core_base::hex::encode(
            &postcard::to_allocvec(&KindSelection {
                kind: Name::new("memory.record"),
                limit: 0,
            })
            .unwrap(),
        );

        // Concurrent readers swarm the door while a writer commits sequenced records.
        let readers = 6usize;
        let done = Arc::new(AtomicBool::new(false));
        let barrier = Arc::new(Barrier::new(readers + 1));
        let mut handles = Vec::with_capacity(readers);
        for tid in 0..readers {
            let door = door.clone();
            let read_by_kind_args = read_by_kind_args.clone();
            let done = Arc::clone(&done);
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                let mut count = 0u64;
                while count == 0 || !done.load(Ordering::Acquire) {
                    let resp = ask(
                        &door,
                        "call",
                        json!({
                            "verb": READ_BY_KIND.as_str(),
                            "args_raw": read_by_kind_args,
                            "call": format!("swarm-read-{tid}-{count}"),
                        }),
                    );
                    assert_eq!(resp["result"]["answer"], "done", "read failed: {resp}");
                    count += 1;
                }
                count
            }));
        }

        barrier.wait();
        for i in 0..8u64 {
            let put_args = core_base::hex::encode(
                &postcard::to_allocvec(&PutRecordInput {
                    kind: Name::new("memory.record"),
                    text: format!("written-{i}"),
                    fields: Default::default(),
                    source: core_rows::memory::Source::UserStated,
                    level: 0,
                    written_from: Vec::new(),
                    origin: format!("origin-{i}").into_bytes(),
                    occurred: None,
                })
                .unwrap(),
            );
            let resp = ask(
                &door,
                "call",
                json!({
                    "verb": PUT_RECORD.as_str(),
                    "args_raw": put_args,
                    "call": format!("swarm-write-{i}"),
                }),
            );
            assert_eq!(resp["result"]["answer"], "done", "write failed: {resp}");
            // Linearizability barrier: an offloaded read dispatched immediately after the write
            // MUST see the just-committed record on the newly published snapshot.
            let key_hex = resp["result"]["output_raw"].as_str().unwrap();
            let key_bytes = core_base::hex::decode_vec_any_case(key_hex).unwrap();
            let written_key: RowKey = postcard::from_bytes(&key_bytes).unwrap();
            let after = ask(
                &door,
                "call",
                json!({
                    "verb": READ_BY_KIND.as_str(),
                    "args_raw": read_by_kind_args,
                    "call": format!("barrier-read-{i}"),
                }),
            );
            assert_eq!(
                after["result"]["answer"], "done",
                "barrier read failed: {after}"
            );
            let raw_hex = after["result"]["output_raw"].as_str().unwrap();
            let raw_bytes = core_base::hex::decode_vec_any_case(raw_hex).unwrap();
            let rows: Vec<SeenRow> = postcard::from_bytes(&raw_bytes).unwrap();
            assert!(
                rows.iter().any(|seen| seen.key == written_key),
                "post-write read missed just-committed record {written_key:?}: {after}"
            );
        }

        done.store(true, Ordering::Release);
        for h in handles {
            assert!(h.join().unwrap() > 0);
        }

        let stopped = ask(&door, "stop", json!({}));
        assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
        serving.join().unwrap().unwrap();
    }
}
