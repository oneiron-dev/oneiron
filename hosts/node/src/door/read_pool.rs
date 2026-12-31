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
    AnswerMeta, Asked, DOOR_ROWS_READ, Ends, LogReceipt, Params, Reply, Request, Side, What, error,
    log_name, needs_report_reconcile, refused_call_for_declared, result, unix_ms,
};
use crate::forms::Forms;
use crate::{Host, ws};
use core_base::register::Name;
use core_gate::call::BoundKey;
use core_gate::call::read_view::PureReadOutcome;
use core_gate::types::{CallAnswer, CallId, CallReq, Clock, Times};
use core_gate::{Gate, GateReadView};
use core_pack_api::Declaration;
use serde_json::{Value, json};
use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError, RwLock, mpsc};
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
        let store_epoch = view.snapshot_epoch();
        let seq = view.seq();
        let initial = Arc::new(ReadPoolSnapshot {
            epoch: 1,
            store_epoch,
            seq,
            view,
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
    Bound(BoundReadJob),
    Rpc(RpcReadJob),
    RpcBatch(RpcBatchReadJob),
}

struct RpcJob<T> {
    request: T,
    complete: ws::Complete<ws::Answer>,
    came: Instant,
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

struct LineReadJob {
    one: Asked,
    id: Value,
    req: CallReq,
    asked: Times,
    times: Times,
    model: bool,
    omit_raw: bool,
    restored_asked: Option<(CallId, Times)>,
    snapshot: Arc<ReadPoolSnapshot>,
    pending: mpsc::Sender<()>,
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
pub(super) struct ReadContext {
    forms: Arc<Forms>,
    clock: Arc<dyn Clock + Send + Sync>,
    place_from_input: BTreeSet<Name>,
}

impl From<&Host> for ReadContext {
    fn from(host: &Host) -> Self {
        Self {
            forms: host.forms.clone(),
            clock: host.clock.clone(),
            place_from_input: host.place_from_input.clone(),
        }
    }
}

// The bound-request test supplies already-framed requests and its own clock per dispatch.
#[cfg(test)]
impl From<Arc<Forms>> for ReadContext {
    fn from(forms: Arc<Forms>) -> Self {
        Self {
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

/// Submission only: a connection cannot publish a view, take fallbacks or own worker threads.
#[derive(Clone)]
pub(super) struct ReadPoolHandle(Arc<PoolShared>);

type NotQueued<T> = (T, ws::Complete<ws::Answer>);

impl ReadPoolHandle {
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
        if !self.0.config.is_enabled() {
            return Err((request, complete));
        }
        // Check every item against the very view the worker will use.
        let snapshot = self.0.slot.load();
        if !eligible(&request, &snapshot.view) {
            return Err((request, complete));
        }
        let job = RpcJob {
            request,
            complete,
            came,
            snapshot,
        };
        self.0
            .enqueue(job, wrap)
            .map_err(|job| (job.request, job.complete))
    }
}

/// Bounded multi-threaded read-worker pool owned by [`Host::serve_on`].
pub struct ReadPool {
    shared: Arc<PoolShared>,
    fallback_rx: mpsc::Receiver<FallbackWork>,
    threads: Vec<JoinHandle<()>>,
    last_logged_total: u64,
}

impl ReadPool {
    /// Starts the bounded read-worker pool with `config` and initial committed `view`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start(
        config: ReadPoolConfig,
        view: GateReadView,
        context: impl Into<ReadContext>,
        linked: Vec<Declaration>,
        wake_tx: mpsc::Sender<Asked>,
        waiting: Arc<AtomicBool>,
        peer_wake_pending: Arc<AtomicBool>,
        trace: bool,
    ) -> Self {
        let config = ReadPoolConfig::bounded(config.workers, config.queue_capacity);
        let (fallback_tx, fallback_rx) = mpsc::channel();
        let ReadContext {
            forms,
            clock,
            place_from_input,
        } = context.into();
        let shared = Arc::new(PoolShared {
            config,
            queue: Mutex::new(QueueState {
                jobs: VecDeque::with_capacity(config.queue_capacity.min(256)),
                closed: !config.is_enabled(),
            }),
            available: Condvar::new(),
            slot: SnapshotSlot::new(view),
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
            fallback_rx,
            threads,
            last_logged_total: 0,
        }
    }

    pub(super) fn handle(&self) -> ReadPoolHandle {
        ReadPoolHandle(Arc::clone(&self.shared))
    }

    pub(super) fn queue_capacity(&self) -> usize {
        self.shared.config.queue_capacity
    }

    /// Publishes a fresh [`GateReadView`] into the lock-free snapshot slot whenever the Gate's
    /// underlying store publication epoch has advanced (single atomic compare when unchanged).
    pub fn sync_view(&self, gate: &Gate) -> u64 {
        let current_store_epoch = gate.store_snapshot_epoch();
        if self.threads.is_empty() || self.shared.slot.store_epoch() == current_store_epoch {
            return self.shared.slot.epoch();
        }
        self.shared.slot.publish(gate.read_view())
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
        let parsed = (|| -> Option<(Value, Params, Side)> {
            let (line_text, side) = match &one.what {
                What::Line { line, side, .. } => (line.as_str(), *side),
                _ => return None,
            };
            let request = serde_json::from_str::<Request<'_>>(line_text).ok()?;
            if request.method.as_deref() != Some("call") {
                return None;
            }
            let id = request.id.unwrap_or(Value::Null);
            let params: Params = request
                .params
                .map(|raw| serde_json::from_str(raw.get()))
                .transpose()
                .ok()?
                .unwrap_or_default();
            Some((id, params, side))
        })();
        let Some((id, params, side)) = parsed else {
            return Err(one);
        };
        if params.taken == Some(true) {
            return Err(one);
        }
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
        let (presented, asked, restored_asked) = match presented {
            Some(presented) => {
                let removed = host.asked.remove(&call);
                let asked = removed.unwrap_or(times);
                (presented, asked, removed.map(|at| (call, at)))
            }
            None => {
                let Some(signed) = host.gate.present_signing_key(call, times) else {
                    return Err(one);
                };
                (signed, times, None)
            }
        };

        let job = LineReadJob {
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
            asked,
            times,
            model,
            omit_raw,
            restored_asked,
            snapshot,
            pending: pending.clone(),
        };

        self.shared.enqueue(job, PoolJob::Line).map_err(|job| {
            if let Some((call, at)) = job.restored_asked {
                host.asked.insert(call, at);
            }
            self.shared.wake_door_loop();
            job.one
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
            PoolJob::Bound(job) => execute_bound_job(job),
            PoolJob::Rpc(job) => execute_rpc_job(&shared, job),
            PoolJob::RpcBatch(job) => execute_rpc_batch_job(&shared, job),
        }
        shared.metrics.leave_active();
        shared.metrics.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

fn execute_line_job(shared: &PoolShared, mut job: LineReadJob) {
    let answering = Instant::now();
    let rows_before = core_store::thread_rows_read();
    let called = job.req.verb.clone();
    let outcome = job
        .snapshot
        .view
        .eval_pure_read(job.req, job.asked, job.times);
    let rows = core_store::thread_rows_read().saturating_sub(rows_before);
    DOOR_ROWS_READ.fetch_add(rows, Ordering::Relaxed);

    let answer = match outcome {
        PureReadOutcome::Done(answer) | PureReadOutcome::Refused { answer, .. } => answer,
        PureReadOutcome::Fallback => {
            shared.return_fallback(FallbackWork {
                one: job.one,
                restored_asked: job.restored_asked,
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
        job.one.answer(reply, Ends::Nothing, &job.pending);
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
) -> Option<(Result<Value, ws_rpc::NotDone>, bool)> {
    let req = call.bound_req(&shared.place_from_input);
    let times = shared.clock.now();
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
        || eval_rpc(shared, &job.snapshot, &job.request),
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
                let (value, disconnect) = eval_rpc(shared, &job.snapshot, call)?;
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
    use core_secret::Signature;
    use proofs_host::Machine;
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
        let (send, asked) = mpsc::channel();
        let waiting = Arc::default();
        let pool = ReadPool::start(
            ReadPoolConfig::bounded(2, 8),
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
