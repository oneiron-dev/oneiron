//! The door loop is the sole writer. Read workers see immutable snapshots published at
//! commit boundaries. A full queue leaves the call on the writer. A worker that discovers
//! a need for a receipt, a Grant update or another mutation returns the untouched request
//! and restores any consumed challenge timestamp before waking the writer.

use super::ws_rpc::{self, Call, ParsedBatchCall, RpcBatch};
use super::{
    Answer, AnswerMeta, Answers, Asked, DOOR_ROWS_READ, Ends, Params, Reply, Request, Side, What,
    call_parts_with, needs_report_reconcile, unix_ms,
};
use crate::challenges::Challenges;
use crate::forms::Forms;
use crate::{Host, ws};
use core_base::register::Name;
use core_gate::call::BoundKey;
use core_gate::call::read_view::PureReadOutcome;
use core_gate::types::{CallId, CallReq, Clock, Times};
use core_gate::{Gate, GateReadView};
use core_pack_api::Declaration;
use core_people::Presented;
use core_secret::Signature;
use serde_json::Value;
use std::cell::Cell;
use std::collections::{BTreeSet, VecDeque};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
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
    pub speculative_queue_depth: u64,
    pub pending_interactive_fallbacks: u64,
    pub pending_speculative_fallbacks: u64,
    pub peak_concurrency: u64,
    pub snapshot_epoch: u64,
}

#[derive(Default)]
struct MetricCounters {
    dispatched: AtomicU64,
    inline_fallback: AtomicU64,
    queue_depth: AtomicU64,
    speculative_queue_depth: AtomicU64,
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
    pub(super) speculative: bool,
}

const SPECULATIVE_PREWARM_VERB: &str = "recall.prewarm";

fn is_speculative_verb(verb: &Name) -> bool {
    verb.as_str() == SPECULATIVE_PREWARM_VERB
}

/// Reserves at least one live worker for interactive reads (`0` when fewer than 2 live workers
/// exist so a 1-worker pool or partial spawn/panic never starves interactive `talk.read.room`).
fn max_speculative_workers(live_workers: usize) -> usize {
    if live_workers < 2 {
        0
    } else {
        (live_workers / 4).max(1).min(live_workers - 1)
    }
}

/// Maximum slots (queued + pending fallbacks) the speculative lane may consume out of
/// `total_capacity`. Always `0` when `total_capacity <= 1` or `max_speculative_workers == 0`,
/// and strictly `<= total_capacity - 1` so interactive reads always retain at least
/// `total_capacity - spec_cap` guaranteed headroom while still able to use 100% of
/// `total_capacity` when speculative traffic is idle.
fn speculative_queue_capacity(total_capacity: usize, live_workers: usize) -> usize {
    if total_capacity <= 1 || max_speculative_workers(live_workers) == 0 {
        0
    } else {
        (total_capacity / 4).max(1).min(total_capacity - 1)
    }
}

enum PoolJob {
    Line(LineReadJob),
    DirectLine(DirectLineReadJob),
    Bound(BoundReadJob),
    Rpc(RpcReadJob),
    RpcBatch(RpcBatchReadJob),
}

trait IntoPoolJob: Sized {
    fn is_speculative(&self) -> bool;
    fn into_pool_job(self) -> PoolJob;
}

impl IntoPoolJob for LineReadJob {
    fn is_speculative(&self) -> bool {
        is_speculative_verb(&self.line.req.verb)
    }
    fn into_pool_job(self) -> PoolJob {
        PoolJob::Line(self)
    }
}

impl IntoPoolJob for DirectLineReadJob {
    fn is_speculative(&self) -> bool {
        is_speculative_verb(&self.line.req.verb)
    }
    fn into_pool_job(self) -> PoolJob {
        PoolJob::DirectLine(self)
    }
}

impl IntoPoolJob for BoundReadJob {
    fn is_speculative(&self) -> bool {
        is_speculative_verb(&self.req.verb)
    }
    fn into_pool_job(self) -> PoolJob {
        PoolJob::Bound(self)
    }
}

impl IntoPoolJob for RpcReadJob {
    fn is_speculative(&self) -> bool {
        is_speculative_verb(self.request.verb())
    }
    fn into_pool_job(self) -> PoolJob {
        PoolJob::Rpc(self)
    }
}

impl IntoPoolJob for RpcBatchReadJob {
    fn is_speculative(&self) -> bool {
        !self.request.calls.is_empty()
            && self.request.calls.iter().all(|item| {
                matches!(item, ParsedBatchCall::Ready(call) if is_speculative_verb(call.verb()))
            })
    }
    fn into_pool_job(self) -> PoolJob {
        PoolJob::RpcBatch(self)
    }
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
    fn fallback(self, shared: &PoolShared, what: fn(Box<T>) -> What, speculative: bool) {
        shared.return_fallback(FallbackWork {
            one: Asked::rpc(what(Box::new(self.request)), self.complete, self.came),
            restored_asked: None,
            speculative,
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
    speculative: VecDeque<PoolJob>,
    active_speculative: usize,
    closed: bool,
}

struct PoolShared {
    config: ReadPoolConfig,
    queue: Mutex<QueueState>,
    available: Condvar,
    slot: SnapshotSlot,
    receiving: AtomicBool,
    asked: Arc<Mutex<Challenges>>,
    stopping: Arc<AtomicBool>,
    forms: Arc<Forms>,
    clock: Arc<dyn Clock + Send + Sync>,
    place_from_input: BTreeSet<Name>,
    linked: Arc<Vec<Declaration>>,
    live_workers: AtomicUsize,
    metrics: MetricCounters,
    pending_interactive_fallbacks: AtomicU64,
    pending_speculative_fallbacks: AtomicU64,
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
        let params = Params::read(request.params).ok()?;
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
            let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
            if self.stopping.load(Ordering::Acquire) {
                return None;
            }
            asked.insert_all(&calls, times);
        }
        let reply = super::with_host_moments(reply, snapshot.view.active_host_moments());
        let mut meta = AnswerMeta::single(Some("challenge"), params.verb.as_deref());
        let id = request.id.unwrap_or(Value::Null);
        Some((meta.line_reply(id, Ok(reply)), meta))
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
        let mut waiting = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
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
        self.enqueue(job).map_err(|job| {
            waiting.insert(call, asked);
            job.line.one
        })
    }

    fn pending_fallbacks_total(&self) -> u64 {
        self.pending_interactive_fallbacks.load(Ordering::Acquire)
            + self.pending_speculative_fallbacks.load(Ordering::Acquire)
    }

    fn record_depths(&self, queue: &QueueState) {
        self.metrics.queue_depth.store(
            (queue.jobs.len() + queue.speculative.len()) as u64,
            Ordering::Relaxed,
        );
        self.metrics
            .speculative_queue_depth
            .store(queue.speculative.len() as u64, Ordering::Relaxed);
    }

    fn enqueue<T: IntoPoolJob>(&self, job: T) -> Result<(), T> {
        let speculative = job.is_speculative();
        let total_cap = self.config.queue_capacity as u64;
        // P1-A: Acquire `self.queue` BEFORE reading `live_workers` (and decrement `live_workers`
        // under `self.queue` in `LiveWorkerGuard::drop`), serializing speculative admission with
        // worker-exit draining so a speculative job can NEVER be pushed after `live_workers < 2`.
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        let live = self.live_workers.load(Ordering::Acquire);
        let spec_cap = speculative_queue_capacity(self.config.queue_capacity, live) as u64;
        let interactive_reserved = total_cap.saturating_sub(spec_cap);
        let inter_used =
            queue.jobs.len() as u64 + self.pending_interactive_fallbacks.load(Ordering::Acquire);
        let spec_used = queue.speculative.len() as u64
            + self.pending_speculative_fallbacks.load(Ordering::Acquire);
        let total_used = inter_used.saturating_add(spec_used);
        let full = if speculative {
            // Speculative lane has its own strict bound + pending-fallback accounting AND respects
            // total queue capacity so a burst of speculative fallbacks never grows unbounded or
            // eats into interactive headroom.
            spec_cap == 0 || spec_used >= spec_cap || total_used >= total_cap
        } else {
            // Interactive reads may use up to 100% of `total_cap` when speculative is idle, and
            // ALWAYS retain at least `interactive_reserved` (`total_cap - spec_cap`) even if
            // speculative workers just returned pending fallbacks.
            inter_used >= total_cap
                || (total_used >= total_cap && inter_used >= interactive_reserved)
        };
        if queue.closed || full {
            self.metrics.inline_fallback.fetch_add(1, Ordering::Relaxed);
            return Err(job);
        }
        let should_notify =
            !speculative || queue.active_speculative < max_speculative_workers(live);
        if speculative {
            queue.speculative.push_back(job.into_pool_job());
        } else {
            queue.jobs.push_back(job.into_pool_job());
        }
        self.record_depths(&queue);
        self.metrics.dispatched.fetch_add(1, Ordering::Relaxed);
        self.metrics.in_flight.fetch_add(1, Ordering::AcqRel);
        drop(queue);
        if should_notify {
            self.available.notify_one();
        }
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
        let counter = if fallback.speculative {
            &self.pending_speculative_fallbacks
        } else {
            &self.pending_interactive_fallbacks
        };
        self.metrics.inline_fallback.fetch_add(1, Ordering::Relaxed);
        // Increment lane pending counter BEFORE sending and BEFORE decrementing in_flight so
        // `is_idle()` never observes a transient zero during handoff back to the door loop.
        counter.fetch_add(1, Ordering::AcqRel);
        if self.fallback_tx.send(fallback).is_err() {
            counter.fetch_sub(1, Ordering::AcqRel);
            return;
        }
        self.wake_door_loop();
    }
}

fn line_call(line: &str) -> Option<(Value, Params)> {
    call_request(serde_json::from_str(line).ok()?)
}

fn call_request(request: Request<'_>) -> Option<(Value, Params)> {
    let (id, params) = request.into_call()?;
    (params.taken != Some(true)).then_some((id.unwrap_or(Value::Null), params))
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
                verb: verb.clone(),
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
                shared.enqueue(job).map_err(|job| job.line.one)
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

    #[allow(clippy::result_large_err)]
    pub(super) fn try_offload_rpc(
        &self,
        call: Call,
        complete: ws::Complete<ws::Answer>,
        came: Instant,
    ) -> Result<(), NotQueued<Call>> {
        self.try_submit(call, complete, came, eligible)
    }

    #[allow(clippy::result_large_err)]
    pub(super) fn try_offload_rpc_batch(
        &self,
        batch: RpcBatch,
        complete: ws::Complete<ws::Answer>,
        came: Instant,
    ) -> Result<(), NotQueued<RpcBatch>> {
        self.try_submit(batch, complete, came, |batch, view| {
            batch.subs.is_empty()
                && !batch.calls.is_empty()
                && batch
                    .calls
                    .iter()
                    .all(|item| matches!(item, ParsedBatchCall::Ready(call) if eligible(call, view)))
        })
    }

    fn try_submit<T>(
        &self,
        request: T,
        complete: ws::Complete<ws::Answer>,
        came: Instant,
        eligible: fn(&T, &GateReadView) -> bool,
    ) -> Result<(), NotQueued<T>>
    where
        RpcJob<T>: IntoPoolJob,
    {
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
            .enqueue(job)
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
    enabled: bool,
    last_logged_total: u64,
}

impl ReadPool {
    pub(super) fn start(
        config: ReadPoolConfig,
        host: &Host,
        wake_tx: mpsc::Sender<Asked>,
        waiting: Arc<AtomicBool>,
        peer_wake_pending: Arc<AtomicBool>,
        trace: bool,
    ) -> Self {
        let config = ReadPoolConfig::bounded(config.workers, config.queue_capacity);
        let (fallback_tx, fallback_rx) = mpsc::channel();
        let view = host.gate.read_view();
        let owner = OwnerBinding {
            retry_after: AtomicU64::new(u64::MAX),
            nonce: Cell::new(0),
        };
        let owner_bound = if config.is_enabled() {
            owner.bind_owner_key(&host.gate, host.clock.now(), 1)
        } else {
            None
        };
        let shared = Arc::new(PoolShared {
            config,
            queue: Mutex::new(QueueState {
                jobs: VecDeque::with_capacity(config.queue_capacity.min(256)),
                speculative: VecDeque::new(),
                active_speculative: 0,
                closed: !config.is_enabled(),
            }),
            available: Condvar::new(),
            slot: SnapshotSlot::new_with_owner(view, owner_bound),
            receiving: AtomicBool::new(false),
            asked: host.asked.shared.clone(),
            stopping: host.stopping.clone(),
            forms: host.forms.clone(),
            clock: host.clock.clone(),
            place_from_input: host.place_from_input.clone(),
            linked: Arc::new(host.linked.clone()),
            live_workers: AtomicUsize::new(0),
            metrics: MetricCounters::default(),
            pending_interactive_fallbacks: AtomicU64::new(0),
            pending_speculative_fallbacks: AtomicU64::new(0),
            fallback_tx,
            wake_tx,
            waiting,
            peer_wake_pending,
            trace,
        });
        let mut threads = Vec::with_capacity(config.workers);
        if config.is_enabled() {
            for idx in 0..config.workers {
                let worker = Arc::clone(&shared);
                let builder = std::thread::Builder::new().name(format!("door-read-{idx}"));
                shared.live_workers.fetch_add(1, Ordering::AcqRel);
                match builder.spawn(move || run_pool_thread(worker)) {
                    Ok(handle) => threads.push(handle),
                    Err(e) => {
                        shared.live_workers.fetch_sub(1, Ordering::AcqRel);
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
        let enabled = !threads.is_empty();
        Self {
            shared,
            owner,
            fallback_rx,
            threads,
            enabled,
            last_logged_total: 0,
        }
    }

    pub(super) fn handle(&self) -> ReadPoolHandle {
        ReadPoolHandle(Arc::downgrade(&self.shared))
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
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
            && self.shared.pending_fallbacks_total() == 0
    }

    /// Current observability counters snapshot.
    pub fn metrics(&self) -> ReadPoolMetrics {
        ReadPoolMetrics {
            workers: self.shared.live_workers.load(Ordering::Acquire),
            queue_capacity: self.shared.config.queue_capacity,
            dispatched: self.shared.metrics.dispatched.load(Ordering::Relaxed),
            inline_fallback: self.shared.metrics.inline_fallback.load(Ordering::Relaxed),
            queue_depth: self.shared.metrics.queue_depth.load(Ordering::Relaxed),
            speculative_queue_depth: self
                .shared
                .metrics
                .speculative_queue_depth
                .load(Ordering::Relaxed),
            pending_interactive_fallbacks: self
                .shared
                .pending_interactive_fallbacks
                .load(Ordering::Acquire),
            pending_speculative_fallbacks: self
                .shared
                .pending_speculative_fallbacks
                .load(Ordering::Acquire),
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
            "host.read_pool: {} workers={} queue_cap={} dispatched={} inline_fallback={} queue_depth={} spec_queue_depth={} pending_inter_fb={} pending_spec_fb={} peak_concurrency={} snapshot_epoch={}",
            unix_ms(),
            m.workers,
            m.queue_capacity,
            m.dispatched,
            m.inline_fallback,
            m.queue_depth,
            m.speculative_queue_depth,
            m.pending_interactive_fallbacks,
            m.pending_speculative_fallbacks,
            m.peak_concurrency,
            m.snapshot_epoch,
        );
    }

    pub(super) fn wake_for_fallbacks(&self) {
        if self.shared.pending_fallbacks_total() != 0 {
            self.shared.wake_door_loop();
        }
    }

    /// Receives the next job that fell back from a read worker to the main loop, if any.
    pub(super) fn try_recv_fallback(&self) -> Option<FallbackWork> {
        let item = self.fallback_rx.try_recv().ok()?;
        if item.speculative {
            self.shared
                .pending_speculative_fallbacks
                .fetch_sub(1, Ordering::AcqRel);
        } else {
            self.shared
                .pending_interactive_fallbacks
                .fetch_sub(1, Ordering::AcqRel);
        }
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
        self.shared.enqueue(job).map_err(|job| {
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
        self.shared.enqueue(job).map_err(|job| job.req)?;
        Ok(reply_rx)
    }

    fn join_workers(&mut self) {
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

    /// Workers can still return calls to the writer until the last thread has joined.
    pub(super) fn shutdown_draining(&mut self, mut on_fallback: impl FnMut(FallbackWork)) {
        self.join_workers();
        while let Some(fallback) = self.try_recv_fallback() {
            on_fallback(fallback);
        }
        self.log_metrics_if_changed();
    }
}

impl Drop for ReadPool {
    fn drop(&mut self) {
        if !self.threads.is_empty() {
            self.join_workers();
        }
    }
}

struct SpeculativeSlot<'a>(&'a PoolShared);

impl Drop for SpeculativeSlot<'_> {
    fn drop(&mut self) {
        let mut queue = self
            .0
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        queue.active_speculative = queue.active_speculative.saturating_sub(1);
        let notify = !queue.speculative.is_empty() || queue.closed;
        drop(queue);
        if notify {
            self.0.available.notify_all();
        }
    }
}

fn return_stranded_job(shared: &PoolShared, job: PoolJob) {
    match job {
        PoolJob::Line(job) => {
            let speculative = is_speculative_verb(&job.line.req.verb);
            shared.return_fallback(FallbackWork {
                one: job.line.one,
                restored_asked: job.restored_asked,
                speculative,
            });
        }
        PoolJob::DirectLine(job) => {
            let speculative = is_speculative_verb(&job.line.req.verb);
            shared.return_fallback(FallbackWork {
                one: job.line.one,
                restored_asked: None,
                speculative,
            });
        }
        PoolJob::Bound(job) => {
            let _ = job.reply.send(PureReadOutcome::Fallback);
        }
        PoolJob::Rpc(job) => {
            let speculative = is_speculative_verb(job.request.verb());
            job.fallback(shared, What::Rpc, speculative);
        }
        PoolJob::RpcBatch(job) => {
            let speculative = job.is_speculative();
            job.fallback(shared, What::RpcBatch, speculative);
        }
    }
    shared.metrics.in_flight.fetch_sub(1, Ordering::AcqRel);
}

struct LiveWorkerGuard<'a>(&'a PoolShared);

impl Drop for LiveWorkerGuard<'_> {
    fn drop(&mut self) {
        // P1-A: Hold `self.queue` across both decrementing `live_workers` AND draining stranded
        // jobs so concurrent `enqueue()` calls cannot observe a stale `live_workers >= 2` and
        // push an unpoppable speculative job after the drain completes.
        let (remaining, stranded): (usize, Vec<PoolJob>) = {
            let mut queue = self
                .0
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let remaining = self.0.live_workers.fetch_sub(1, Ordering::AcqRel) - 1;
            let out = if remaining == 0 {
                let q = &mut *queue;
                q.closed = true;
                q.jobs.drain(..).chain(q.speculative.drain(..)).collect()
            } else if max_speculative_workers(remaining) == 0 {
                queue.speculative.drain(..).collect()
            } else {
                Vec::new()
            };
            self.0.record_depths(&queue);
            (remaining, out)
        };
        for job in stranded {
            return_stranded_job(self.0, job);
        }
        if remaining == 0 {
            self.0.available.notify_all();
        }
    }
}

struct WorkerJobGuard<'a>(&'a PoolShared);

impl<'a> WorkerJobGuard<'a> {
    fn enter(shared: &'a PoolShared) -> Self {
        shared.metrics.observe_active();
        Self(shared)
    }
}

impl Drop for WorkerJobGuard<'_> {
    fn drop(&mut self) {
        self.0.metrics.leave_active();
        self.0.metrics.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

fn run_pool_thread(shared: Arc<PoolShared>) {
    let _live_guard = LiveWorkerGuard(&shared);
    loop {
        let next = {
            let mut queue = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if let Some(job) = queue.jobs.pop_front() {
                    shared.record_depths(&queue);
                    break Some((job, false));
                }
                let max_spec = max_speculative_workers(shared.live_workers.load(Ordering::Acquire));
                if queue.active_speculative < max_spec
                    && let Some(job) = queue.speculative.pop_front()
                {
                    queue.active_speculative += 1;
                    shared.record_depths(&queue);
                    break Some((job, true));
                }
                if queue.closed
                    && queue.jobs.is_empty()
                    && (queue.speculative.is_empty() || max_spec == 0)
                {
                    break None;
                }
                queue = shared
                    .available
                    .wait(queue)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let Some((job, speculative)) = next else {
            return;
        };
        // CRITICAL (P1-1): use lazy `then`, NEVER eager `then_some`, so interactive jobs never
        // construct and drop a `SpeculativeSlot` and undercount `active_speculative`.
        let _speculative_slot = speculative.then(|| SpeculativeSlot(&shared));
        let _job_guard = WorkerJobGuard::enter(&shared);
        match job {
            PoolJob::Line(job) => execute_line_job(&shared, job),
            PoolJob::DirectLine(job) => execute_direct_line_job(&shared, job),
            PoolJob::Bound(job) => execute_bound_job(job),
            PoolJob::Rpc(job) => execute_rpc_job(&shared, job),
            PoolJob::RpcBatch(job) => execute_rpc_batch_job(&shared, job, speculative),
        }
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
            let speculative = is_speculative_verb(&called);
            shared.return_fallback(FallbackWork {
                one: job.one,
                restored_asked,
                speculative,
            });
            return;
        }
    };

    let formatted =
        Answers::Read(&shared.forms, &shared.linked).line(&called, answer, job.model, job.omit_raw);

    if let What::Line { ref mut meta, .. } = job.one.what {
        *meta = AnswerMeta::single(Some("call"), Some(called.as_str()));
        let reply = meta.line_reply(job.id, formatted);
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
    let value =
        Answers::Read(&shared.forms, &shared.linked).rpc(call.verb(), answer, call.omit_raw);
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
        let speculative = is_speculative_verb(job.request.verb());
        return job.fallback(shared, What::Rpc, speculative);
    };
    let bytes = ws_rpc::line(value).into_bytes();
    let _ = (job.complete)(if disconnect {
        ws::Answer::last(bytes)
    } else {
        bytes.into()
    });
}

fn execute_rpc_batch_job(shared: &PoolShared, job: RpcBatchReadJob, all_speculative: bool) {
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
                // In a mixed read-only batch (`!all_speculative`), OR if live workers fell below 2
                // mid-batch (P2-G), fast-skip `recall.prewarm` items so interactive reads never
                // wait behind new cold lexical searches while preserving snapshot, ordering, auth,
                // and GA-1 receipt semantics (P1-4).
                let skip_spec = is_speculative_verb(call.verb())
                    && (!all_speculative
                        || max_speculative_workers(shared.live_workers.load(Ordering::Acquire))
                            == 0);
                let _skip = skip_spec.then(core_pack_api::body::skip_speculative_work_here);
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
        return job.fallback(shared, What::RpcBatch, all_speculative);
    };
    let _ = (job.complete)(if aborted {
        ws::Answer::last(bytes)
    } else {
        bytes.into()
    });
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::Opening;
    use core_gate::core_body::part_a::memory::{
        KindSelection, PUT_RECORD, PutRecordInput, READ_BY_KIND, SeenRow,
    };
    use core_gate::core_body::part_b::vault as vault_verbs;
    use core_gate::types::CallAnswer;
    use core_pack_api::ActInput;
    use core_people::Presented;
    use core_rows::scope::Moment;
    use core_rows::store::RowKey;
    use core_rows::time::StepObserver;
    use core_secret::Signature;
    use proofs_host::Machine;
    use proofs_host::program::wait_for;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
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
        bind(machine, opening(machine))
    }

    fn bind(machine: &Machine, args: Opening) -> (Host, BoundKey) {
        let host = Host::open(args).unwrap();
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
            host,
            send.clone(),
            Arc::clone(&waiting),
            Arc::default(),
            false,
        );
        let route =
            ws_rpc::Route::new(send, waiting, host.forms.clone()).with_read_pool(pool.handle());
        (pool, route, asked)
    }

    fn note(name: &str) -> PutRecordInput {
        PutRecordInput {
            kind: Name::new("memory.record"),
            text: format!("written-{name}"),
            fields: Default::default(),
            source: core_rows::memory::Source::UserStated,
            level: 0,
            written_from: Vec::new(),
            origin: name.as_bytes().to_vec(),
            occurred: None,
        }
    }

    fn selection() -> KindSelection {
        KindSelection {
            kind: Name::new("memory.record"),
            limit: 0,
        }
    }

    fn receipts() -> vault_verbs::ReceiptsAsk {
        vault_verbs::ReceiptsAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
        }
    }

    pub(in crate::door) fn put_record(name: &str) -> Value {
        json!({"verb": PUT_RECORD.as_str(), "args": note(name), "call": name})
    }

    pub(in crate::door) fn records(name: &str) -> Value {
        json!({"verb": READ_BY_KIND.as_str(), "args": selection(), "call": name})
    }

    pub(in crate::door) fn assert_visible(write: Value, read: Value) {
        fn raw(reply: &Value) -> Vec<u8> {
            proofs_host::shows!(reply, {"result":{"answer":"done"}});
            core_base::hex::decode_vec(reply["result"]["output_raw"].as_str().unwrap()).unwrap()
        }
        let key: RowKey = proofs_host::decode(&raw(&write));
        let rows: Vec<SeenRow> = proofs_host::decode(&raw(&read));
        assert!(rows.iter().any(|row| row.key == key), "stale read: {read}");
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

    struct Writer {
        pool: ReadPool,
        host: Host,
        machine: Machine,
        asked: mpsc::Receiver<Asked>,
        pending: mpsc::Sender<()>,
    }

    impl Writer {
        fn new(capacity: usize) -> Self {
            let machine = Machine::new();
            let (host, _) = bound_machine(&machine);
            let (pool, _, asked) = pool_with_capacity(&host, capacity);
            Self {
                pool,
                host,
                machine,
                asked,
                pending: mpsc::channel().0,
            }
        }

        fn next(&self) -> Asked {
            self.asked.recv_timeout(UNIX_WAIT).unwrap()
        }

        fn queued(&self, peer: &mut UnixPeer, side: Side, line: &str) -> Asked {
            peer.send(line);
            let one = self.next();
            assert_line(&one, side, line);
            one
        }

        fn answer(&mut self, one: Asked) {
            self.host.take_up(
                one,
                false,
                &self.pending,
                None,
                None,
                None,
                Some(&self.pool),
            );
        }

        // A returned read occupies the only slot until the writer takes it back.
        fn backpressure(&mut self, side: Side, full: Value) {
            assert!(matches!(self.next().what, What::PeerWake));
            let before = self.pool.metrics();
            let (mut peer, served) = unix_pair(&self.pool, side, None);
            let one = self.queued(&mut peer, side, &call_line(full));
            let after = self.pool.metrics();
            assert_eq!(after.inline_fallback, before.inline_fallback + 1);
            assert_eq!(after.dispatched, before.dispatched);
            self.answer(one);
            assert_eq!(peer.reply()["result"]["answer"], "done");
            drop(peer);
            served.join().unwrap();
        }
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
        let mut writer = Writer::new(8);
        let signer = caller(&writer.host);
        let (mut owner, owners) = unix_pair(&writer.pool, Side::Owners, None);
        let (mut seat, seats) = unix_pair(&writer.pool, Side::Seats, None);
        owner.send(&challenge_line(json!({"calls":["first","second"]})));
        let reply = owner.reply();
        let list = &reply["result"]["challenges"];
        owner.call(signed_read(&signer, "first", &list[0]));
        let params = signed_read(&signer, "second", &list[1]);
        seat.call(params.clone());
        assert_eq!(writer.pool.metrics().dispatched, 2);
        assert!(writer.host.asked.lock().is_empty());
        let one = writer.queued(&mut seat, Side::Seats, &call_line(params));
        let refused = writer
            .pool
            .try_offload(&mut writer.host, one, &writer.pending)
            .unwrap_err();
        writer.answer(refused);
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
        let mut writer = Writer::new(1);
        let signer = caller(&writer.host);
        let (mut seat, served) = unix_pair(&writer.pool, Side::Seats, None);
        seat.send(&challenge_line(json!({"calls":["refused","full"]})));
        let reply = seat.reply();
        let list = &reply["result"]["challenges"];
        let mut params = signed_read(&signer, "refused", &list[0]);
        params["args"]["kind"] = "memory.unknown".into();
        let refused = call_line(params);
        writer.machine.later(1);
        seat.send(&refused);
        writer.backpressure(Side::Seats, signed_read(&signer, "full", &list[1]));
        assert_eq!(writer.pool.metrics().inline_fallback, 2);

        let call = CallId::of(&[b"refused"]);
        writer.host.challenge(call);
        let mut lines = crate::door::DoorQueue {
            asked: &writer.asked,
            pending: &writer.pending,
            deferred: Default::default(),
        };
        let one = lines.next_fallback(&mut writer.host, &writer.pool).unwrap();
        assert_line(&one, Side::Seats, &refused);
        writer.answer(one);
        let answer = seat.reply();
        assert_eq!(proofs_host::program::word(&answer), "gate.unknown_kind");
        assert!(answer["error"]["data"]["receipt"].is_object());
        assert_eq!(
            writer.host.asked.remove(&call),
            Some(writer.host.clock.now())
        );
        assert!(writer.host.asked.lock().is_empty());
        drop(seat);
        served.join().unwrap();
    }

    #[test]
    fn malformed_or_stopping_challenges_are_left_wholly_to_the_writer() {
        let mut writer = Writer::new(8);
        let (mut seat, served) = unix_pair(&writer.pool, Side::Seats, None);
        let bad = challenge_line(json!({"calls":["prefix",3]}));
        let one = writer.queued(&mut seat, Side::Seats, &bad);
        assert!(writer.host.asked.lock().is_empty());
        writer.answer(one);
        assert_eq!(seat.reply()["error"]["code"], -32602);
        writer.host.stopping.store(true, Ordering::Release);
        writer.host.asked_behind_stop = Some(Vec::new());
        let late = challenge_line(json!({"call":"late"}));
        let one = writer.queued(&mut seat, Side::Seats, &late);
        writer
            .host
            .take_up(one, false, &writer.pending, None, None, None, None);
        let call = CallId::of(&[b"late"]);
        assert_eq!(seat.reply()["result"]["call"], json!(call));
        assert_eq!(writer.host.asked_behind_stop.as_ref().unwrap()[0].0, call);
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
            |line| handle.try_offload_direct_line(line, Side::Owners, &stream, Instant::now());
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
        let mut writer = Writer::new(8);
        assert!(writer.pool.shared.slot.load().owner_bound.is_some());
        let (mut peer, served) = unix_pair(&writer.pool, Side::Seats, None);
        let one = writer.queued(&mut peer, Side::Seats, &call_line(records("no proof")));
        assert_eq!(writer.pool.metrics().dispatched, 0);
        writer.answer(one);
        assert_eq!(
            peer.reply()["error"]["data"]["word"],
            crate::door::NOT_THE_OWNERS_SIDE
        );
        drop(peer);
        served.join().unwrap();
    }

    #[test]
    fn unix_direct_read_pool_fallback_on_disconnect_and_privileged_and_backpressure() {
        let mut writer = Writer::new(1);
        let observer = Arc::new(StepObserver::new(Arc::new(|| 0)));
        let (mut peer, served) = unix_pair(&writer.pool, Side::Owners, Some(observer.clone()));
        let mut taken = records("taken");
        taken["taken"] = true.into();
        let call = CallId::of(&[b"proved"]);
        let proof = writer
            .host
            .gate
            .present_signing_key(call, writer.host.clock.now())
            .unwrap();
        let Presented::Key { key, signature } = proof else {
            panic!("expected a key proof")
        };
        let mut proved = records("proved");
        proved["as"] = json!({"key": key, "signature": signature});

        let privileged = json!({"verb":vault_verbs::RECEIPTS.as_str(), "args":receipts()});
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

            let one = writer.queued(&mut peer, Side::Owners, &line);
            assert_eq!(one.steps.is_some(), profile);
            assert_eq!(writer.pool.metrics().dispatched, 0);
            writer.answer(one);
            peer.reply();
        }

        peer.call(records("repeat"));
        for name in ["repeat", "stale binding"] {
            let request = call_line(records(name));
            if name == "repeat" {
                peer.send(&request);
                writer.backpressure(Side::Owners, records("full"));
                assert_eq!(writer.pool.metrics().dispatched, 2);
            } else {
                let foreign = Machine::new();
                let (_, stale) = bound_machine(&foreign);
                writer
                    .pool
                    .shared
                    .slot
                    .publish_with_owner(writer.host.gate.read_view(), Some(stale));
                peer.send(&request);
            }
            let fallback = wait_for("owner read returned to writer", || {
                writer.pool.try_recv_fallback()
            });
            assert!(fallback.restored_asked.is_none());
            assert_line(&fallback.one, Side::Owners, &request);
            writer.answer(fallback.one);
            assert_eq!(peer.reply()["result"]["answer"], "done");
        }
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
            speculative: false,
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

        let slot = SnapshotSlot::new(host.gate.read_view());
        with_readers(
            4,
            |_| {
                let slot = &slot;
                let mut previous = 0;
                move || {
                    let epoch = slot.load().epoch;
                    assert!(epoch >= previous);
                    previous = epoch;
                }
            },
            || {
                for _ in 0..200 {
                    slot.publish(host.gate.read_view());
                }
            },
        );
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

        let (host, bound) = bind(&machine, args);
        let (wake_tx, _wake_rx) = mpsc::channel();
        let mut pool = ReadPool::start(
            ReadPoolConfig::bounded(4, 20),
            &host,
            wake_tx,
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
            false,
        );

        let dispatch = |call, verb, input| {
            let req = CallReq {
                call,
                verb,
                input,
                presented: Presented::Key {
                    key: bound.key(),
                    signature: Signature::from_stored(&[0]).unwrap(),
                },
                for_whom: None,
                place: core_vault::log::log_place(),
            };
            pool.try_dispatch_bound(bound.clone(), req, host.clock.as_ref())
        };
        let privileged = proofs_host::frame(postcard::to_allocvec(&receipts()).unwrap());
        let call = CallId::of(&[b"privileged"]);
        assert!(dispatch(call, vault_verbs::RECEIPTS, privileged).is_err());
        assert_eq!(pool.metrics().dispatched, 0);
        let input = ActInput {
            args: postcard::to_allocvec(&selection()).unwrap(),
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

            let id = CallId::of(&[b"bound-read", &i.to_le_bytes()]);
            let result = dispatch(id, READ_BY_KIND, input.clone());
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

    // Signal even when a writer assertion fails, before the scope joins its readers.
    fn with_readers<R: FnMut() + Send>(
        count: usize,
        reader: impl Fn(usize) -> R,
        write: impl FnOnce(),
    ) {
        struct Done<'a>(&'a AtomicBool);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }
        let done = AtomicBool::new(false);
        let start = Barrier::new(count + 1);
        std::thread::scope(|scope| {
            let _finish = Done(&done);
            for id in 0..count {
                let mut read = reader(id);
                let (start, done) = (&start, &done);
                scope.spawn(move || {
                    start.wait();
                    loop {
                        read();
                        if done.load(Ordering::Acquire) {
                            break;
                        }
                    }
                });
            }
            start.wait();
            write();
        });
    }

    #[test]
    fn door_serve_executes_concurrent_reads_beside_writes_and_preserves_linearizability() {
        use crate::door::live::Door;
        use proofs_host::seats::raw;
        let machine = Machine::new();
        let (host, _) = bound_machine(&machine);
        let view = host.gate.read_view();
        assert!(view.is_offloadable_read(&READ_BY_KIND));
        assert!(!view.is_offloadable_read(&vault_verbs::RECEIPTS));
        let door = Door::serve(machine, host);
        let at = &door.path;
        let call = |name: String, verb: Name, input: String| {
            let params = json!({"verb":verb.as_str(), "args_raw": input, "call": name});
            let mut peer = UnixPeer::new(UnixStream::connect(at).unwrap());
            peer.send(&call_line(params));
            peer.reply()
        };
        let read = |name| call(name, READ_BY_KIND, raw(&selection()));
        with_readers(
            6,
            |id| {
                let mut count = 0;
                move || {
                    let answer = read(format!("swarm-read-{id}-{count}"));
                    assert_eq!(answer["result"]["answer"], "done", "{answer}");
                    count += 1;
                }
            },
            || {
                for i in 0..8 {
                    let record = note(&format!("origin-{i}"));
                    let written = call(format!("write-{i}"), PUT_RECORD, raw(&record));
                    assert_visible(written, read(format!("barrier-read-{i}")));
                }
            },
        );
        door.stop();
    }

    #[test]
    fn talk_reaction_put_and_read_room_never_block_behind_recall_prewarm() {
        use core_base::fingerprint::Id;
        use core_gate::core_body::part_a::scope::{MAKE_ROOM, Nothing};
        use core_pack_api::ActInput;
        use pack_recall_ranking::forms::{PrewarmArgs, PrewarmReply};
        use pack_recall_ranking::prewarm::DEFAULT_PREWARM_DEADLINE_MS;
        use pack_talk::forms::{
            End, PartArgs, PostArgs, Posted, Reacted, ReactionArgs, ReadRoomInput,
            RoomPageWithSources, TurnPlacing,
        };
        use pack_talk::turn_files::PostInput;
        use std::sync::atomic::AtomicU64;

        // Deterministic SteadyClock that freezes ONLY the first recall.prewarm worker on entry
        // until released, and can later simulate a deadline jump past DEFAULT_PREWARM_DEADLINE_MS.
        struct PrewarmPauseClock {
            arm_pause: AtomicBool,
            entered: mpsc::Sender<()>,
            resume: Mutex<()>,
            jump_deadline: AtomicBool,
            jump_calls: AtomicU64,
        }
        impl core_gate::types::SteadyClock for PrewarmPauseClock {
            fn micros(&self) -> u64 {
                if self.arm_pause.swap(false, Ordering::AcqRel) {
                    let _ = self.entered.send(());
                    drop(self.resume.lock().unwrap_or_else(PoisonError::into_inner));
                }
                if self.jump_deadline.load(Ordering::Acquire) {
                    let n = self.jump_calls.fetch_add(1, Ordering::Relaxed);
                    if n == 0 {
                        return 1_000_000;
                    }
                    return 1_000_000 + (DEFAULT_PREWARM_DEADLINE_MS + 50) * 1_000;
                }
                1_000_000
            }
        }

        let (entered_tx, entered_rx) = mpsc::channel();
        let clock = Arc::new(PrewarmPauseClock {
            arm_pause: AtomicBool::new(false),
            entered: entered_tx,
            resume: Mutex::new(()),
            jump_deadline: AtomicBool::new(false),
            jump_calls: AtomicU64::new(0),
        });

        let talk_decl = pack_talk::declaration();
        let recall_decl = pack_recall_ranking::declaration();
        let place = core_vault::log::log_place();

        let machine = Machine::new();
        let mut open = opening(&machine);
        open.compiled = vec![talk_decl.clone(), recall_decl.clone()];
        open.bodies = vec![
            Arc::new(pack_talk::body()),
            Arc::new(pack_recall_ranking::body()),
        ];
        open.forms.push(pack_talk::forms);
        open.forms.push(pack_recall_ranking::forms);
        open.ports.steady = Some(clock.clone());
        let mut host = Host::open(open).expect("open host with talk + recall");
        machine.at(1_100);

        let owner_call = |host: &mut Host, tag: &str, verb: Name, args: Vec<u8>| -> Vec<u8> {
            let now = host.clock.now();
            let call = CallId::of(&[tag.as_bytes()]);
            let presented = host.gate.present_signing_key(call, now).unwrap();
            let input = postcard::to_allocvec(&ActInput {
                args,
                place: (verb != core_pack::verbs::INSTALL).then_some(place),
                ..ActInput::default()
            })
            .unwrap();
            let req = CallReq {
                call,
                verb: verb.clone(),
                input,
                presented,
                for_whom: None,
                place,
            };
            match host.gate.call(req, now) {
                core_gate::types::CallAnswer::Done { output, .. } => output,
                other => panic!("{tag} ({verb}) did not finish done: {other:?}"),
            }
        };
        for (i, decl) in [talk_decl, recall_decl].into_iter().enumerate() {
            owner_call(
                &mut host,
                &format!("install-prewarm-test-{i}"),
                core_pack::verbs::INSTALL,
                decl.encode(),
            );
            let now = host.clock.now();
            let report = host.gate.tick(now, core_gate::tick::TickBudget::default());
            assert!(report.refused.is_empty(), "{:?}", report.refused);
        }

        let room: Id = postcard::from_bytes(&owner_call(
            &mut host,
            "make-room",
            MAKE_ROOM,
            postcard::to_allocvec(&Nothing).unwrap(),
        ))
        .unwrap();
        let posted: Posted = postcard::from_bytes(&owner_call(
            &mut host,
            "post-initial-turn",
            pack_talk::verbs::TURN_POST,
            postcard::to_allocvec(&PostInput {
                post: PostArgs {
                    placing: TurnPlacing {
                        room,
                        thread: None,
                        head: None,
                        answers: None,
                        addressed: Vec::new(),
                        once_for: None,
                        continues: None,
                        regenerates: None,
                        started_session: None,
                    },
                    parts: vec![PartArgs {
                        text: "nonblocking prewarm room conversation about river cranes".into(),
                        quote: None,
                    }],
                    end: End::Complete,
                    level: None,
                },
                files: Vec::new(),
                host_ended: false,
                views: Vec::new(),
                comment: None,
                choice: None,
                notes: Vec::new(),
            })
            .unwrap(),
        ))
        .unwrap();
        let _: RowKey = postcard::from_bytes(&owner_call(
            &mut host,
            "put-initial-record",
            PUT_RECORD,
            postcard::to_allocvec(&note("nonblocking prewarm river cranes record")).unwrap(),
        ))
        .unwrap();
        machine.later(1_000);
        let host = &mut host;
        let view = host.gate.read_view();
        assert!(
            view.is_offloadable_read(&pack_recall_ranking::verbs::PREWARM),
            "recall.prewarm must be eligible for off-loop ReadPool execution"
        );
        assert!(view.is_offloadable_read(&pack_talk::verbs::READ_ROOM));
        assert!(!view.is_offloadable_read(&pack_talk::verbs::REACTION_PUT));

        // 2-worker ReadPool => max_speculative_workers(2) == 1, reserving 1 worker strictly
        // for interactive reads (talk.read.room) while recall.prewarm runs off the writer loop.
        let (send, asked) = mpsc::channel();
        let waiting = Arc::default();
        let mut pool = ReadPool::start(
            ReadPoolConfig::bounded(2, 16),
            &*host,
            send.clone(),
            Arc::clone(&waiting),
            Arc::default(),
            false,
        );
        let pending = mpsc::channel().0;

        let (mut prewarm_peer_1, t_pre1) = unix_pair(&pool, Side::Owners, None);
        let (mut prewarm_peer_2, t_pre2) = unix_pair(&pool, Side::Owners, None);
        let (mut reaction_peer, t_react) = unix_pair(&pool, Side::Owners, None);
        let (mut room_peer, t_room) = unix_pair(&pool, Side::Owners, None);

        let prewarm_params = |call_name: &str, draft: &str| {
            let args = PrewarmArgs {
                draft: draft.into(),
                effort: Some("light".into()),
                ..PrewarmArgs::default()
            };
            json!({
                "verb": pack_recall_ranking::verbs::PREWARM.as_str(),
                "place": place,
                "args": args,
                "call": call_name,
            })
        };

        // Hold Worker #0 frozen inside recall.prewarm #1, and queue recall.prewarm #2 behind it.
        let paused_guard = clock.resume.lock().unwrap();
        clock.arm_pause.store(true, Ordering::Release);
        prewarm_peer_1.send(&call_line(prewarm_params(
            "prewarm-slow-1",
            "nonblocking prewarm river cranes record",
        )));
        entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("recall.prewarm #1 must enter ReadPool worker without touching writer loop");
        assert!(
            matches!(asked.try_recv(), Err(mpsc::TryRecvError::Empty)),
            "recall.prewarm #1 must bypass writer queue"
        );
        prewarm_peer_2.send(&call_line(prewarm_params(
            "prewarm-queued-2",
            "second queued prewarm river cranes draft",
        )));
        wait_for("prewarm #2 queued in speculative lane", || {
            let q = pool.shared.queue.lock().unwrap();
            (q.active_speculative == 1 && q.speculative.len() == 1).then_some(())
        });

        // 1) While recall.prewarm #1 is blocked in ReadPool AND #2 is queued, talk.reaction.put
        //    must execute immediately on the writer loop without waiting for recall.prewarm.
        let reaction_args = ReactionArgs {
            room,
            turn: posted.turn,
            message: posted.messages.last().copied(),
            mark: "🔥".into(),
        };
        let react_params = json!({
            "verb": pack_talk::verbs::REACTION_PUT.as_str(),
            "place": place,
            "args": reaction_args,
            "call": "react-during-prewarm",
        });
        reaction_peer.send(&call_line(react_params));
        let write_one = asked
            .recv_timeout(Duration::from_secs(2))
            .expect("talk.reaction.put must reach writer loop immediately");
        host.take_up(
            write_one,
            false,
            &pending,
            None,
            None,
            None,
            Some(&pool),
        );
        let react_reply = reaction_peer.reply();
        assert_eq!(react_reply["result"]["answer"], "done", "{react_reply}");
        let reacted: Reacted = postcard::from_bytes(
            &core_base::hex::decode_vec(react_reply["result"]["output_raw"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(reacted.stands && reacted.written);
        pool.sync_view(&host.gate);

        // 2) While recall.prewarm #1 is STILL blocked on Worker #0 and #2 is queued in the
        //    speculative lane, talk.read.room must execute immediately on reserved Worker #1
        //    with zero writer fallback and observe the committed reaction.
        let make_read_room = |call_name: &str| {
            json!({
                "verb": pack_talk::verbs::READ_ROOM.as_str(),
                "place": place,
                "args": ReadRoomInput {
                    room,
                    after: None,
                    rows: Some(10),
                    order: None,
                    limit: None,
                    exchange: false,
                    speech_only: false,
                    roots_only: false,
                },
                "call": call_name,
            })
        };
        room_peer.send(&call_line(make_read_room("read-room-during-prewarm")));
        let room_reply = room_peer.reply();
        assert_eq!(room_reply["result"]["answer"], "done", "{room_reply}");
        let page: RoomPageWithSources = postcard::from_bytes(
            &core_base::hex::decode_vec(room_reply["result"]["output_raw"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(page.page.turns.len(), 1);
        assert_eq!(pool.metrics().inline_fallback, 0);
        assert!(
            matches!(asked.try_recv(), Err(mpsc::TryRecvError::Empty)),
            "talk.read.room must stay off the writer loop"
        );

        // P1-1 regression: interactive talk.read.room MUST NOT have dropped a SpeculativeSlot;
        // active_speculative remains 1, prewarm #2 stays queued, and a SECOND talk.read.room
        // still completes immediately while prewarm #1 remains paused!
        {
            let q = pool.shared.queue.lock().unwrap();
            assert_eq!(
                q.active_speculative, 1,
                "interactive job must NEVER release another job's speculative slot"
            );
            assert_eq!(
                q.speculative.len(),
                1,
                "prewarm #2 must remain queued while prewarm #1 holds the sole speculative slot"
            );
        }
        room_peer.send(&call_line(make_read_room("read-room-second-during-prewarm")));
        let room_reply_2 = room_peer.reply();
        assert_eq!(room_reply_2["result"]["answer"], "done", "{room_reply_2}");
        assert_eq!(pool.metrics().inline_fallback, 0);

        // P1-4 regression: mixed RPC batches over ws_rpc::Route while Worker #0 is paused on
        // prewarm #1:
        // (a) `[recall.prewarm, talk.read.room]` runs off-loop on reserved interactive Worker #1,
        //     fast-skips the bundled prewarm (`busy=true, warmed=false`), and serves talk.read.room
        //     immediately without touching the writer!
        // (b) `[recall.prewarm, talk.reaction.put]` routes to writer, fast-skips prewarm on writer
        //     (`busy=true, warmed=false`), and commits talk.reaction.put!
        let ws_route = ws_rpc::Route::new(send.clone(), Arc::default(), host.forms.clone())
            .with_read_pool(pool.handle());
        let bind_now = host.clock.now();
        let bind_call = CallId::of(&[b"prewarm-batch-bind"]);
        let bind_proof = host.gate.present_signing_key(bind_call, bind_now).unwrap();
        let ws_bound = host.gate.bind_key(bind_call, &bind_proof, bind_now).unwrap();
        let (mut ws_sock, _) = crate::door::ws_rpc::tests::connected(&ws_route, ws_bound);

        let mixed_read_batch = json!({
            "calls": [
                prewarm_params("mixed-batch-prewarm-ro", "mixed read batch prewarm fast skip"),
                make_read_room("mixed-batch-read-room"),
            ]
        });
        ws_sock.send(ws_rpc::METHOD_BATCH, 10, mixed_read_batch);
        let ro_resp = ws_sock.read("rpc.batch.response");
        let ro_items = ro_resp["result"]["results"].as_array().unwrap();
        assert_eq!(ro_items.len(), 2, "{ro_resp}");
        assert_eq!(ro_items[0]["result"]["answer"], "done", "{ro_resp}");
        let ro_pre: PrewarmReply = postcard::from_bytes(
            &core_base::hex::decode_vec(ro_items[0]["result"]["output_raw"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(
            ro_pre.busy && !ro_pre.warmed,
            "bundled prewarm in mixed read-only batch must fast-skip: {ro_pre:?}"
        );
        assert_eq!(ro_items[1]["result"]["answer"], "done", "{ro_resp}");
        assert_eq!(pool.metrics().inline_fallback, 0);

        let mixed_write_batch = json!({
            "calls": [
                prewarm_params("mixed-batch-prewarm-rw", "mixed write batch prewarm fast skip"),
                json!({
                    "verb": pack_talk::verbs::REACTION_PUT.as_str(),
                    "place": place,
                    "args": ReactionArgs {
                        room,
                        turn: posted.turn,
                        message: posted.messages.last().copied(),
                        mark: "✅".into(),
                    },
                    "call": "mixed-batch-reaction-put",
                }),
            ]
        });
        ws_sock.send(ws_rpc::METHOD_BATCH, 11, mixed_write_batch);
        let rw_one = asked
            .recv_timeout(Duration::from_secs(2))
            .expect("mixed write batch routes to writer loop");
        host.take_up(rw_one, false, &pending, None, None, None, Some(&pool));
        let rw_resp = ws_sock.read("rpc.batch.response");
        let rw_items = rw_resp["result"]["results"].as_array().unwrap();
        assert_eq!(rw_items.len(), 2, "{rw_resp}");
        let rw_pre: PrewarmReply = postcard::from_bytes(
            &core_base::hex::decode_vec(rw_items[0]["result"]["output_raw"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(
            rw_pre.busy && !rw_pre.warmed,
            "bundled prewarm in mixed write batch must fast-skip on writer: {rw_pre:?}"
        );
        assert_eq!(rw_items[1]["result"]["answer"], "done", "{rw_resp}");

        // P1-2 & P1-3 regression: fill the remaining speculative slots (cap=16, 2 workers =>
        // spec_cap=4; prewarm #2 holds slot 1/4, so 3 more fill slots 2..=4/4), then verify:
        // (a) overflow prewarm falls back to writer and `host.take_up(..., Some(&pool))` answers
        //     `done` with `busy=true, warmed=false` without running lexical search;
        // (b) even with speculative lane saturated, `talk.read.room` STILL runs off-loop with
        //     zero interactive fallback!
        let mut fill_peers = Vec::new();
        for idx in 3..=5 {
            let (mut p, t) = unix_pair(&pool, Side::Owners, None);
            p.send(&call_line(prewarm_params(
                &format!("prewarm-fill-{idx}"),
                &format!("queued speculative filler draft {idx} river cranes"),
            )));
            fill_peers.push((p, t));
        }
        wait_for("speculative lane reaches spec_cap 4", || {
            (pool.shared.queue.lock().unwrap().speculative.len() == 4).then_some(())
        });
        assert_eq!(pool.metrics().speculative_queue_depth, 4);

        let (mut overflow_peer, t_overflow) = unix_pair(&pool, Side::Owners, None);
        overflow_peer.send(&call_line(prewarm_params(
            "prewarm-overflow-writer-skip",
            "overflow prewarm must fast-skip lexical search on writer",
        )));
        let overflow_one = asked
            .recv_timeout(Duration::from_secs(2))
            .expect("overflowed speculative prewarm routes to writer loop");
        host.take_up(overflow_one, false, &pending, None, None, None, Some(&pool));
        let overflow_reply = overflow_peer.reply();
        assert_eq!(overflow_reply["result"]["answer"], "done", "{overflow_reply}");
        let overflow_out: PrewarmReply = postcard::from_bytes(
            &core_base::hex::decode_vec(overflow_reply["result"]["output_raw"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(
            overflow_out.busy && !overflow_out.warmed,
            "writer-loop prewarm must fast-skip: {overflow_out:?}"
        );
        drop(overflow_peer);
        t_overflow.join().unwrap();

        let fallback_after_overflow = pool.metrics().inline_fallback;
        assert_eq!(fallback_after_overflow, 1);
        room_peer.send(&call_line(make_read_room("read-room-during-spec-overflow")));
        let room_reply_3 = room_peer.reply();
        assert_eq!(room_reply_3["result"]["answer"], "done", "{room_reply_3}");
        assert_eq!(
            pool.metrics().inline_fallback,
            fallback_after_overflow,
            "speculative saturation must never force talk.read.room to fallback"
        );

        // 3) Release the paused prewarm worker and confirm all queued prewarm calls finish off-loop.
        drop(paused_guard);
        for (peer, label) in [(&mut prewarm_peer_1, "prewarm-1"), (&mut prewarm_peer_2, "prewarm-2")]
        {
            let reply = peer.reply();
            assert_eq!(reply["result"]["answer"], "done", "{label}: {reply}");
            let out: PrewarmReply = proofs_host::decode(
                &core_base::hex::decode_vec(reply["result"]["output_raw"].as_str().unwrap())
                    .unwrap(),
            );
            assert!(out.warmed, "{label}: expected warmed=true, got {out:?}");
        }
        for (mut p, t) in fill_peers {
            let reply = p.reply();
            assert_eq!(reply["result"]["answer"], "done", "{reply}");
            drop(p);
            t.join().unwrap();
        }
        assert_eq!(pool.metrics().inline_fallback, fallback_after_overflow);

        // 4) Verify bounded timeout also executes cleanly off-loop on ReadPool without fallback.
        clock.jump_calls.store(0, Ordering::Release);
        clock.jump_deadline.store(true, Ordering::Release);
        prewarm_peer_1.send(&call_line(prewarm_params(
            "prewarm-timeout-offloop",
            "uncached timeout river cranes verification draft",
        )));
        let timed_reply = prewarm_peer_1.reply();
        assert_eq!(timed_reply["result"]["answer"], "done", "{timed_reply}");
        assert_eq!(
            timed_reply["result"]["receipt"]["partial"], true,
            "{timed_reply}"
        );
        let timed_out: PrewarmReply = postcard::from_bytes(
            &core_base::hex::decode_vec(timed_reply["result"]["output_raw"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(!timed_out.warmed);
        assert_eq!(timed_out.candidate_rows, 0);
        assert_eq!(pool.metrics().inline_fallback, fallback_after_overflow);

        drop((ws_sock, prewarm_peer_1, prewarm_peer_2, reaction_peer, room_peer));
        for t in [t_pre1, t_pre2, t_react, t_room] {
            t.join().unwrap();
        }
        pool.shutdown_draining(|_| {});
        assert!(pool.is_idle());
    }

    #[test]
    fn single_worker_pool_and_speculative_fallbacks_never_starve_interactive_reads() {
        use pack_recall_ranking::forms::{PrewarmArgs, PrewarmReply};

        let recall_decl = pack_recall_ranking::declaration();
        let machine = Machine::new();
        let mut args = opening(&machine);
        args.compiled = vec![recall_decl.clone()];
        args.bodies = vec![Arc::new(pack_recall_ranking::body())];
        args.forms.push(pack_recall_ranking::forms);
        let mut host = Host::open(args).unwrap();
        machine.at(1_100);
        let place = core_vault::log::log_place();
        let now = host.clock.now();
        let call = CallId::of(&[b"install-recall-1w"]);
        let proof = host.gate.present_signing_key(call, now).unwrap();
        let input = postcard::to_allocvec(&ActInput {
            args: recall_decl.encode(),
            ..ActInput::default()
        })
        .unwrap();
        let installed = host.gate.call(
            CallReq {
                call,
                verb: core_pack::verbs::INSTALL,
                input,
                presented: proof,
                for_whom: None,
                place,
            },
            now,
        );
        assert!(matches!(installed, CallAnswer::Done { .. }), "{installed:?}");
        let report = host.gate.tick(now, core_gate::tick::TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);

        // (a) 1-worker pool: max_speculative_workers(1) == 0, speculative_queue_capacity == 0.
        //     `recall.prewarm` must NEVER occupy the sole worker; it routes to writer and
        //     fast-skips (`busy=true, warmed=false`), while interactive reads stay off-loop!
        let (send, asked) = mpsc::channel();
        let pool1 = ReadPool::start(
            ReadPoolConfig::bounded(1, 8),
            &host,
            send,
            Arc::default(),
            Arc::default(),
            false,
        );
        let pending = mpsc::channel().0;
        let (mut p_pre, t_pre) = unix_pair(&pool1, Side::Owners, None);
        let (mut p_read, t_read) = unix_pair(&pool1, Side::Owners, None);
        p_pre.send(&call_line(json!({
            "verb": pack_recall_ranking::verbs::PREWARM.as_str(),
            "place": place,
            "args": PrewarmArgs {
                draft: "single worker pool must not run prewarm".into(),
                effort: Some("light".into()),
                ..PrewarmArgs::default()
            },
            "call": "prewarm-1w",
        })));
        let one = asked
            .recv_timeout(Duration::from_secs(2))
            .expect("1-worker pool must reject speculative prewarm to writer");
        host.take_up(one, false, &pending, None, None, None, Some(&pool1));
        let pre_reply = p_pre.reply();
        let pre_out: PrewarmReply = postcard::from_bytes(
            &core_base::hex::decode_vec(pre_reply["result"]["output_raw"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(pre_out.busy && !pre_out.warmed, "{pre_out:?}");

        let fb_before = pool1.metrics().inline_fallback;
        p_read.send(&call_line(records("interactive-1w")));
        let read_reply = p_read.reply();
        assert_eq!(read_reply["result"]["answer"], "done", "{read_reply}");
        assert_eq!(pool1.metrics().inline_fallback, fb_before);
        drop((p_pre, p_read));
        t_pre.join().unwrap();
        t_read.join().unwrap();
        drop(pool1);

        // (b) P1-3: Pending speculative fallbacks at spec_cap block new speculative prewarms
        //     without EVER blocking interactive reads on a 2-worker pool!
        let (send2, asked2) = mpsc::channel();
        let pool2 = ReadPool::start(
            ReadPoolConfig::bounded(2, 4),
            &host,
            send2,
            Arc::default(),
            Arc::default(),
            false,
        );
        // With total_cap=4 and 2 live workers, spec_cap=1 and interactive_reserved=3.
        pool2.shared.return_fallback(FallbackWork {
            one: Asked {
                what: What::PeerWake,
                reply: Reply::None,
                came: Instant::now(),
                steps: None,
                items: Vec::new(),
            },
            restored_asked: None,
            speculative: true,
        });
        let _ = asked2.recv_timeout(Duration::from_secs(2));
        assert_eq!(pool2.metrics().pending_speculative_fallbacks, 1);
        assert_eq!(pool2.metrics().pending_interactive_fallbacks, 0);

        let (mut p_spec, t_spec) = unix_pair(&pool2, Side::Owners, None);
        let (mut p_inter, t_inter) = unix_pair(&pool2, Side::Owners, None);
        p_spec.send(&call_line(json!({
            "verb": pack_recall_ranking::verbs::PREWARM.as_str(),
            "place": place,
            "args": PrewarmArgs {
                draft: "blocked by speculative pending fallback".into(),
                effort: Some("light".into()),
                ..PrewarmArgs::default()
            },
            "call": "prewarm-fb-cap",
        })));
        let spec_one = asked2
            .recv_timeout(Duration::from_secs(2))
            .expect("speculative fallback at spec_cap must reject further speculative prewarms");
        host.take_up(spec_one, false, &pending, None, None, None, Some(&pool2));
        assert_eq!(p_spec.reply()["result"]["answer"], "done");

        let fb_before_inter = pool2.metrics().inline_fallback;
        p_inter.send(&call_line(records("interactive-under-spec-fb")));
        assert_eq!(p_inter.reply()["result"]["answer"], "done");
        assert_eq!(
            pool2.metrics().inline_fallback,
            fb_before_inter,
            "speculative pending fallbacks must NEVER starve interactive reads"
        );
        let _ = pool2.try_recv_fallback();
        assert_eq!(pool2.metrics().pending_speculative_fallbacks, 0);
        drop((p_spec, p_inter));
        t_spec.join().unwrap();
        t_inter.join().unwrap();
    }
}
