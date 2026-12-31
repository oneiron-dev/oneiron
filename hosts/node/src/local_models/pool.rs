//! Portable persistent supervised worker pool for local inference runtimes.
//!
//! Keeps one supervised worker per active model (`BlobHash`), reuses loaded workers across calls
//! with zero extra process starts, transparently restarts crashed workers, honors an optional
//! idle-unload timeout Setting (`None` = stay loaded), and preserves `host.child_revoked` safety.
//!
//! Contains zero platform-specific code: OS confinement stays strictly inside `child/native`.

use super::device::{Asked, Device, DeviceStats, LoadHandles};
use super::release::{ModelLookupError, VerifiedRuntime};
use super::speculative_prefill::{
    KvPrefillCache, PrefillOutcome, PrefillRequest, validate_prefill_request,
};
use crate::child::native::{
    INPUT_ENCODING_TEXT_JSON, NativeChildLease, NativeLaunchSpec, NativePins, NativeSupervisor,
};
use crate::child::{CHILD_NOT_STARTED, CHILD_REVOKED, ChildBudget};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack_api::ContentHash;
use core_rows::store::BlobHash;
use pack_local_inference::device_talk::{DeviceCall, Ended};
use pack_local_inference::exl3_frame::{
    IncomingFrame, OutgoingFrame, SCHEMA_VERSION, TEXT_JSON, decode_payload, refusal_code,
    text_input_region,
};
use pack_local_inference::launch_identity::neon;
use pack_local_inference::organ_entry::{TextFinish, TextGenerateAsk, TextGenerateOutcome};
use pack_local_inference::runtime_probe::{Readiness, judge_text, qualification_frame};
use pack_local_inference::slot_failure::{Unserved, unserved_answer};
use serde_json::{Map, Value as JsonValue, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const LOCAL_MODEL_BUDGET_SETTING: Name = Name::new("local.on");
const SHUTDOWN_FRAME_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_PROBE_EVENTS: usize = 64;
const SWEEP_INTERVAL: Duration = Duration::from_millis(250);
// Keep a keystroke-triggered frame small even when the worker accepts much larger inputs.
pub(super) const MAX_PREFILL_PROMPT_BYTES: usize = 8 * 1024;

/// Portable framed channel to one supervised native worker process. Dropping a
/// channel must stop its process before the pool returns its GPU reservation.
pub trait WorkerChannel: Send {
    fn send_frame(&mut self, payload: &[u8]) -> Result<(), Refusal>;
    fn send_frame_with_region(
        &mut self,
        payload: &[u8],
        region_bytes: &[u8],
    ) -> Result<(), Refusal>;
    fn recv_frame(&mut self, timeout: Duration) -> Result<Vec<u8>, Refusal>;
    /// Whether a frame, or the end of the worker, waits to be received within `timeout`: a look that costs a quiet
    /// worker nothing.
    fn frame_waits(&mut self, _timeout: Duration) -> Result<bool, Refusal> {
        Ok(true)
    }
    fn is_alive(&self) -> bool;
    fn process_id(&self) -> u32;
    fn guest_id(&self) -> Option<u32>;
    fn reap(self: Box<Self>) -> Result<(), Refusal>;
}

/// Portable launcher producing confined [`WorkerChannel`] leases and enforcing grant revocation.
pub trait WorkerLauncher: Send + Sync {
    fn serve(
        &self,
        spec: &NativeLaunchSpec,
        pins: &NativePins,
        model_bytes: &[u8],
    ) -> Result<Box<dyn WorkerChannel>, Refusal>;
    /// Starts a worker that is given its models later, by handle.
    fn serve_device(&self, _spec: &NativeLaunchSpec) -> Result<Box<dyn WorkerChannel>, Refusal> {
        Err(Refusal::new(
            CHILD_NOT_STARTED,
            "this launcher starts no device worker",
        ))
    }
    fn revoke(&self, grant: &Id) -> usize;
}

impl WorkerChannel for NativeChildLease {
    fn send_frame(&mut self, payload: &[u8]) -> Result<(), Refusal> {
        NativeChildLease::send_frame(self, payload)
    }

    fn send_frame_with_region(
        &mut self,
        payload: &[u8],
        region_bytes: &[u8],
    ) -> Result<(), Refusal> {
        NativeChildLease::send_frame_with_region(self, payload, region_bytes)
    }

    fn recv_frame(&mut self, timeout: Duration) -> Result<Vec<u8>, Refusal> {
        NativeChildLease::recv_frame(self, timeout)
    }

    fn frame_waits(&mut self, timeout: Duration) -> Result<bool, Refusal> {
        NativeChildLease::frame_waits(self, timeout)
    }

    fn is_alive(&self) -> bool {
        NativeChildLease::is_alive(self)
    }

    fn process_id(&self) -> u32 {
        NativeChildLease::process_id(self)
    }

    fn guest_id(&self) -> Option<u32> {
        NativeChildLease::guest_id(self)
    }

    fn reap(self: Box<Self>) -> Result<(), Refusal> {
        let status = (*self).reap()?;
        if status.success() {
            Ok(())
        } else {
            Err(Refusal::new(
                crate::child::CHILD_ENDED,
                format!("worker exited with status {status}"),
            ))
        }
    }
}

impl WorkerLauncher for NativeSupervisor {
    fn serve(
        &self,
        spec: &NativeLaunchSpec,
        pins: &NativePins,
        model_bytes: &[u8],
    ) -> Result<Box<dyn WorkerChannel>, Refusal> {
        let lease = NativeSupervisor::serve(self, spec, pins, model_bytes)?;
        Ok(Box::new(lease))
    }

    fn serve_device(&self, spec: &NativeLaunchSpec) -> Result<Box<dyn WorkerChannel>, Refusal> {
        Ok(Box::new(NativeSupervisor::serve_device(self, spec)?))
    }

    fn revoke(&self, grant: &Id) -> usize {
        NativeSupervisor::revoke(self, grant)
    }
}

/// A reservation lives from before launch through the channel's last drop (or reap).
/// The concrete guard and how it releases the device belong to the host scheduler.
pub type GpuLease = Box<dyn Send>;

/// Admission for a verified CUDA runtime. A refusal must not start an unleased worker.
pub trait GpuLeases: Send + Sync {
    fn acquire(&self, memory_bytes: u64) -> Result<GpuLease, Refusal>;
}

impl std::fmt::Debug for dyn GpuLeases {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GpuLeases")
    }
}

/// Runtime parameters for the persistent worker pool.
#[derive(Clone, Debug)]
pub struct PoolSettings {
    pub pages: u32,
    pub step_timeout: Duration,
    pub memory_bytes: u64,
    pub run_root: Option<PathBuf>,
    /// Required for CUDA only. Admission happens once per worker, not per request.
    pub gpu_leases: Option<Arc<dyn GpuLeases>>,
    /// Idle unload timeout from Setting; `None` = never evict idle workers.
    pub idle_unload_timeout: Option<Duration>,
}

impl Default for PoolSettings {
    fn default() -> Self {
        Self {
            pages: 2,
            step_timeout: Duration::from_secs(60),
            memory_bytes: 4 << 30,
            run_root: None,
            gpu_leases: None,
            idle_unload_timeout: None,
        }
    }
}

impl PoolSettings {
    /// Reserve the verified backend before launch. Keep the guard until the channel is gone.
    pub fn reserve(&self, release: &VerifiedRuntime) -> Result<Option<GpuLease>, Refusal> {
        if !release.needs_cuda_lease() {
            return Ok(None);
        }
        let leases = self.gpu_leases.as_ref().ok_or_else(|| {
            Refusal::new(CHILD_NOT_STARTED, "CUDA workers need a GPU lease provider")
        })?;
        leases.acquire(self.memory_bytes).map(Some)
    }
}

/// Observable worker pool counters for host diagnostics and tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PoolStats {
    pub spawns: u64,
    pub active_workers: usize,
    pub worker_pids: BTreeMap<BlobHash, (u32, Option<u32>)>,
    pub device: DeviceStats,
    pub prefills: PrefillStats,
}

/// Only admitted requests reach these counters. Rejections here are worker
/// refusals, never drafts rejected by the caller-side guardrails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrefillStats {
    pub prefills_attempted: u64,
    pub prefills_completed: u64,
    pub prefills_dedup_hit: u64,
    pub prefills_skipped_cold: u64,
    pub prefills_rejected: u64,
    /// Short name of `prefills_skipped_cold` in the pool snapshot.
    pub skipped_cold: u64,
}

/// Failure modes returned by [`LocalModelPool::generate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenerateError {
    /// Grant was revoked (`host.child_revoked`); never retried.
    Revoked(Refusal),
    /// Worker cleanly refused the request itself (worker stays alive).
    RequestRefused(String),
    /// Model file could not be loaded or failed digest verification.
    ModelLoad(ModelLookupError),
    /// Worker could not be started, qualified, or recovered.
    NotReady(String),
}

type ModelBytesLoader = Box<dyn FnMut() -> Result<Vec<u8>, ModelLookupError> + Send>;

pub(super) enum WorkerKey {
    Model(BlobHash),
    Device,
}

enum PoolCommand {
    TryPrefill {
        model_hash: BlobHash,
        scope_digest: [u8; 32],
        prompt: String,
        reply: mpsc::Sender<Result<PrefillOutcome, GenerateError>>,
    },
    Generate {
        model_hash: BlobHash,
        loader: ModelBytesLoader,
        ask: TextGenerateAsk,
        idle_timeout: Option<Option<Duration>>,
        reply: mpsc::Sender<Result<TextGenerateOutcome, GenerateError>>,
    },
    SetDevice {
        load: LoadHandles,
    },
    Talk {
        asked: Asked,
        idle_timeout: Option<Option<Duration>>,
        reply: mpsc::Sender<Result<Ended, GenerateError>>,
    },
    SetIdleTimeout {
        timeout: Option<Duration>,
        reply: mpsc::Sender<()>,
    },
    Evict {
        worker: WorkerKey,
        reply: mpsc::Sender<bool>,
    },
    Stats {
        reply: mpsc::Sender<PoolStats>,
    },
    #[cfg(test)]
    IdleTimeout {
        reply: mpsc::Sender<Option<Duration>>,
    },
    GrantRevoked,
    Shutdown,
}

struct ActiveWorker {
    // Fields drop in declaration order: kill/reap the child before returning the GPU.
    channel: Box<dyn WorkerChannel>,
    _lease: Option<GpuLease>,
    epoch: String,
    model_pin: String,
    worker_json: JsonValue,
    next_request_id: u64,
    next_buffer_id: u64,
    last_used: Instant,
}

enum WorkerCallError {
    Revoked(Refusal),
    RequestRefused(String),
    Died(String),
}

/// Persistent supervised pool of local inference workers.
///
/// All worker spawns run on one dedicated long-lived supervisor thread so parent-death signals
/// stay bound to the pool lifetime rather than transient door/caller threads.
pub struct LocalModelPool {
    launcher: Arc<dyn WorkerLauncher>,
    grant: Id,
    tx: Option<mpsc::Sender<PoolCommand>>,
    pending: Mutex<usize>,
    thread: Option<JoinHandle<()>>,
    // Describing models must not wait behind a generation on the supervisor thread.
    epoch: Arc<AtomicU64>,
    revoked: AtomicBool,
    /// How often the callers let their talks go: a talk asked before the last time is over.
    let_go: Arc<AtomicU64>,
    #[cfg(test)]
    talks_queued: AtomicU64,
}

impl LocalModelPool {
    /// Creates a persistent pool backed by [`NativeSupervisor`] for a verified runtime release.
    pub fn native(release: VerifiedRuntime, settings: PoolSettings) -> Self {
        let supervisor = Arc::new(NativeSupervisor::new(vec![release.build.clone()]));
        let grant = fresh_grant();
        Self::with_launcher(supervisor, release, grant, settings)
    }

    /// Creates a persistent pool backed by any portable [`WorkerLauncher`].
    pub fn with_launcher(
        launcher: Arc<dyn WorkerLauncher>,
        release: VerifiedRuntime,
        grant: Id,
        settings: PoolSettings,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let epoch = Arc::new(AtomicU64::new(1));
        let state = PoolState {
            prefill_cache: KvPrefillCache::default(),
            prefills: PrefillStats::default(),
            launcher: Arc::clone(&launcher),
            release,
            grant,
            settings,
            workers: BTreeMap::new(),
            spawns: 0,
            device: None,
            epoch: Arc::clone(&epoch),
        };
        let thread = thread::Builder::new()
            .name("host-node-local-models".into())
            .spawn(move || supervisor_loop(rx, state))
            .expect("spawn local-models supervisor thread");
        Self {
            launcher,
            grant,
            tx: Some(tx),
            thread: Some(thread),
            epoch,
            revoked: AtomicBool::new(false),
            pending: Mutex::new(0),
            let_go: Arc::default(),
            #[cfg(test)]
            talks_queued: AtomicU64::new(0),
        }
    }

    /// Runs one text-generation draw on the persistent worker for `model_hash`, spawning and
    /// qualifying it lazily on first use and transparently restarting once if a reused worker died.
    pub fn generate(
        &self,
        model_hash: BlobHash,
        loader: ModelBytesLoader,
        ask: TextGenerateAsk,
    ) -> Result<TextGenerateOutcome, GenerateError> {
        self.send_generate(model_hash, loader, ask, None)
    }

    /// Like [`Self::generate`], updating the pool's idle unload timeout on the supervisor thread
    /// right before serving the request without blocking callers beforehand.
    pub fn generate_with_idle_timeout(
        &self,
        model_hash: BlobHash,
        loader: ModelBytesLoader,
        ask: TextGenerateAsk,
        idle_timeout: Option<Duration>,
    ) -> Result<TextGenerateOutcome, GenerateError> {
        self.send_generate(model_hash, loader, ask, Some(idle_timeout))
    }

    fn send_generate(
        &self,
        model_hash: BlobHash,
        loader: ModelBytesLoader,
        ask: TextGenerateAsk,
        idle_timeout: Option<Option<Duration>>,
    ) -> Result<TextGenerateOutcome, GenerateError> {
        self.request(|reply| PoolCommand::Generate {
            model_hash,
            loader,
            ask,
            idle_timeout,
            reply,
        })?
    }

    /// Validate before touching the pool. A speculative command carries no route,
    /// tools or loader, and cannot request a cold start.
    pub fn try_prefill(&self, req: PrefillRequest) -> Result<PrefillOutcome, GenerateError> {
        let model_hash = match validate_prefill_request(&req, MAX_PREFILL_PROMPT_BYTES) {
            Ok(hash) => hash,
            Err(error) => return Ok(PrefillOutcome::Rejected(error)),
        };
        self.check_grant()?;
        let outcome = self
            .request(|reply| PoolCommand::TryPrefill {
                model_hash,
                scope_digest: req.scope_digest,
                prompt: req.prompt,
                reply,
            })
            .unwrap_or(Ok(PrefillOutcome::SkippedWorkerBusy))?;
        // A revoke can race even a cache hit, which has no channel I/O to report it.
        self.check_grant()?;
        Ok(outcome)
    }

    fn check_grant(&self) -> Result<(), GenerateError> {
        if self.revoked.load(Ordering::Acquire) {
            return Err(GenerateError::Revoked(Refusal::new(
                CHILD_REVOKED,
                "grant revoked",
            )));
        }
        Ok(())
    }

    // Serialize only admission, never the wait for a reply. Ordinary requests
    // still queue immediately; a draft must not queue behind another call.
    fn request<T>(
        &self,
        command: impl FnOnce(mpsc::Sender<T>) -> PoolCommand,
    ) -> Result<T, GenerateError> {
        let Some(tx) = &self.tx else {
            return Err(GenerateError::NotReady("worker pool is shut down".into()));
        };
        let (reply, rx) = mpsc::channel();
        let command = command(reply);
        let mut pending = self.pending.lock().unwrap();
        if matches!(command, PoolCommand::TryPrefill { .. }) && *pending != 0 {
            return Err(GenerateError::NotReady("worker pool is busy".into()));
        }
        #[cfg(test)]
        let talk = matches!(command, PoolCommand::Talk { .. });
        tx.send(command)
            .map_err(|_| GenerateError::NotReady("worker pool thread stopped".into()))?;
        *pending += 1;
        drop(pending);
        #[cfg(test)]
        if talk {
            self.talks_queued.fetch_add(1, Ordering::SeqCst);
        }
        let result = rx.recv();
        *self.pending.lock().unwrap() -= 1;
        result.map_err(|_| GenerateError::NotReady("worker pool dropped reply".into()))
    }

    /// Gives the pool a device worker of its own build, started by the first [`Self::talk`]; `load` loads its handles
    /// after every start.
    pub fn set_device(&self, load: LoadHandles) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(PoolCommand::SetDevice { load });
        }
    }

    /// Asks the device worker one call, of which the caller waits for `time_left` at most, and hears it to its end.
    pub fn talk(
        &self,
        call: DeviceCall,
        time_left: Option<Duration>,
    ) -> Result<Ended, GenerateError> {
        self.send_talk(call, time_left, None)
    }

    /// Like [`Self::talk`], updating the pool's idle unload timeout on the supervisor thread before handling the call
    /// so deadline and cancel state are captured immediately without blocking on the pool thread.
    pub fn talk_with_idle_timeout(
        &self,
        call: DeviceCall,
        time_left: Option<Duration>,
        idle_timeout: Option<Duration>,
    ) -> Result<Ended, GenerateError> {
        self.send_talk(call, time_left, Some(idle_timeout))
    }

    fn send_talk(
        &self,
        call: DeviceCall,
        time_left: Option<Duration>,
        idle_timeout: Option<Option<Duration>>,
    ) -> Result<Ended, GenerateError> {
        let (let_go, before) = (Arc::clone(&self.let_go), self.let_go.load(Ordering::SeqCst));
        let asked = Asked {
            call,
            until: time_left.and_then(|left| Instant::now().checked_add(left)),
            let_go: Box::new(move || let_go.load(Ordering::SeqCst) != before),
        };
        self.request(|reply| PoolCommand::Talk {
            asked,
            idle_timeout,
            reply,
        })?
    }

    #[cfg(test)]
    pub(super) fn talks_queued(&self) -> u64 {
        self.talks_queued.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(super) fn idle_unload_timeout(&self) -> Option<Duration> {
        let tx = self.tx.as_ref()?;
        let (reply_tx, reply_rx) = mpsc::channel();
        tx.send(PoolCommand::IdleTimeout { reply: reply_tx }).ok()?;
        reply_rx.recv().ok().flatten()
    }

    /// The callers let every talk go that was asked so far: the worker is sent the cancel of the one it is at, and no
    /// other of them is sent.
    pub fn cancel_talks(&self) {
        self.let_go.fetch_add(1, Ordering::SeqCst);
    }

    /// Updates the Setting-driven idle unload timeout (`None` = models stay loaded).
    pub fn set_idle_unload_timeout(&self, timeout: Option<Duration>) {
        let _ = self.request(|reply| PoolCommand::SetIdleTimeout { timeout, reply });
    }

    /// Evicts and cleanly shuts down the worker for `model_hash` if loaded.
    pub fn evict_model(&self, model_hash: BlobHash) -> bool {
        self.evict(WorkerKey::Model(model_hash))
    }

    pub(super) fn evict(&self, worker: WorkerKey) -> bool {
        self.request(|reply| PoolCommand::Evict { worker, reply })
            .unwrap_or(false)
    }

    /// Returns current spawn count and live worker PIDs.
    pub fn stats(&self) -> PoolStats {
        let Some(tx) = &self.tx else {
            return PoolStats::default();
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        if tx.send(PoolCommand::Stats { reply: reply_tx }).is_err() {
            return PoolStats::default();
        }
        reply_rx.recv().unwrap_or_default()
    }

    /// A live pool can serve lazily, even when none of its workers are loaded yet.
    pub(super) fn epoch(&self) -> Option<u64> {
        if self.revoked.load(Ordering::Acquire) || self.thread.as_ref()?.is_finished() {
            return None;
        }
        Some(self.epoch.load(Ordering::Relaxed))
    }

    /// Immediately revokes this pool's grant across all live and future workers without blocking
    /// behind the supervisor thread's command queue.
    pub fn revoke(&self) -> usize {
        self.revoked.store(true, Ordering::Release);
        let stopped = self.launcher.revoke(&self.grant);
        // Wake even an idle CPU pool to forget the workers and their warm-ups.
        if let Some(tx) = &self.tx {
            let _ = tx.send(PoolCommand::GrantRevoked);
        }
        stopped
    }
}

impl Drop for LocalModelPool {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(PoolCommand::Shutdown);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn fresh_grant() -> Id {
    let mut salt = [0u8; 16];
    let _ = getrandom::getrandom(&mut salt);
    Id::of(Purpose::new("host.local_models.grant"), &[&salt])
}

struct PoolState {
    prefill_cache: KvPrefillCache,
    prefills: PrefillStats,
    launcher: Arc<dyn WorkerLauncher>,
    release: VerifiedRuntime,
    grant: Id,
    settings: PoolSettings,
    workers: BTreeMap<BlobHash, ActiveWorker>,
    spawns: u64,
    device: Option<Device>,
    epoch: Arc<AtomicU64>,
}

impl PoolState {
    fn launch_spec(&self) -> NativeLaunchSpec {
        NativeLaunchSpec {
            build: self.release.build.hash,
            grant: self.grant,
            budget: ChildBudget {
                step: self.settings.step_timeout,
                answer_bytes: 16 << 20,
                frame_bytes: 16 << 20,
                memory_bytes: self.settings.memory_bytes,
                processes: 32,
                descriptors: 128,
                setting: LOCAL_MODEL_BUDGET_SETTING,
            },
            pages: self.settings.pages,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: self.settings.run_root.clone(),
        }
    }

    fn sweep_idle(&mut self) {
        let timeout = self.settings.idle_unload_timeout;
        let watch = self.release.needs_cuda_lease();
        if timeout.is_none() && !watch {
            return;
        }
        let expired: Vec<BlobHash> = self
            .workers
            .iter()
            .filter(|(_, worker)| {
                timeout.is_some_and(|limit| worker.last_used.elapsed() >= limit)
                    || (watch && !worker.channel.is_alive())
            })
            .map(|(hash, _)| *hash)
            .collect();
        for hash in expired {
            self.evict(WorkerKey::Model(hash));
        }
        if self
            .device
            .as_ref()
            .is_some_and(|d| d.expired(timeout, watch))
        {
            self.evict(WorkerKey::Device);
        }
    }

    fn evict(&mut self, key: WorkerKey) -> bool {
        let evicted = match key {
            WorkerKey::Model(hash) => {
                let Some(worker) = self.remove_worker(hash) else {
                    return false;
                };
                shutdown_worker(worker);
                true
            }
            WorkerKey::Device => self.device.as_mut().is_some_and(Device::evict),
        };
        if evicted {
            self.epoch.fetch_add(1, Ordering::Relaxed);
        }
        evicted
    }

    fn spawn_worker(
        &mut self,
        model_hash: BlobHash,
        loader: &mut ModelBytesLoader,
    ) -> Result<ActiveWorker, GenerateError> {
        let model_bytes = loader().map_err(GenerateError::ModelLoad)?;
        let pins = self.release.pins_for_model(model_hash);
        let spec = self.launch_spec();
        let worker = spawn_and_qualify(
            self.launcher.as_ref(),
            &spec,
            &pins,
            &model_bytes,
            self.settings.step_timeout,
            self.settings
                .reserve(&self.release)
                .map_err(map_start_refusal)?,
        )?;
        self.spawns = self.spawns.saturating_add(1);
        self.epoch.fetch_add(1, Ordering::Relaxed);
        Ok(worker)
    }

    // Cache metadata lives no longer than the qualified process, including when
    // ordinary generation loses a worker and transparently starts a replacement.
    fn remove_worker(&mut self, model_hash: BlobHash) -> Option<ActiveWorker> {
        self.prefill_cache.evict_model(model_hash);
        self.workers.remove(&model_hash)
    }

    fn discard_dead(&mut self, model_hash: BlobHash) {
        if let Some(existing) = self.workers.get(&model_hash)
            && !existing.channel.is_alive()
        {
            self.remove_worker(model_hash);
        }
    }

    fn handle_prefill(
        &mut self,
        model_hash: BlobHash,
        scope_digest: [u8; 32],
        prompt: String,
    ) -> Result<PrefillOutcome, GenerateError> {
        self.prefills.prefills_attempted += 1;
        self.discard_dead(model_hash);
        let Some(worker) = self.workers.get_mut(&model_hash) else {
            self.prefills.prefills_skipped_cold += 1;
            return Ok(PrefillOutcome::SkippedWorkerCold);
        };
        let key = (scope_digest, model_hash, ContentHash::of(prompt.as_bytes()));
        if self.prefill_cache.lookup(key, Instant::now()) {
            self.prefills.prefills_dedup_hit += 1;
            return Ok(PrefillOutcome::DedupHit);
        }

        let prompt_bytes = prompt.len();
        let ask = TextGenerateAsk {
            text: prompt,
            temperature: 0.0,
            top_k: None,
            top_p: None,
            max_tokens: 1,
            seed: Some(0),
        };
        // Never retry, return generated text or forward worker-supplied diagnostics.
        match run_generate(worker, &ask, self.settings.step_timeout) {
            Ok(_) => {
                self.prefill_cache.insert(key, Instant::now());
                self.prefills.prefills_completed += 1;
                Ok(PrefillOutcome::Warmed { prompt_bytes })
            }
            Err(WorkerCallError::Revoked(refusal)) => {
                self.remove_worker(model_hash);
                Err(GenerateError::Revoked(refusal))
            }
            Err(WorkerCallError::RequestRefused(_)) => {
                self.prefills.prefills_rejected += 1;
                Ok(PrefillOutcome::SkippedWorkerBusy)
            }
            Err(WorkerCallError::Died(_)) => {
                self.remove_worker(model_hash);
                Ok(PrefillOutcome::SkippedWorkerBusy)
            }
        }
    }

    fn handle_generate(
        &mut self,
        model_hash: BlobHash,
        mut loader: ModelBytesLoader,
        ask: TextGenerateAsk,
    ) -> Result<TextGenerateOutcome, GenerateError> {
        self.discard_dead(model_hash);
        let reused = self.workers.contains_key(&model_hash);
        if !reused {
            let worker = self.spawn_worker(model_hash, &mut loader)?;
            self.workers.insert(model_hash, worker);
        }

        let attempt = {
            let worker = self
                .workers
                .get_mut(&model_hash)
                .expect("worker just verified or spawned");
            run_generate(worker, &ask, self.settings.step_timeout)
        };

        match attempt {
            Ok(outcome) => Ok(outcome),
            Err(WorkerCallError::Revoked(refusal)) => {
                self.remove_worker(model_hash);
                Err(GenerateError::Revoked(refusal))
            }
            Err(WorkerCallError::RequestRefused(code)) => Err(GenerateError::RequestRefused(code)),
            Err(WorkerCallError::Died(why)) => {
                self.remove_worker(model_hash);
                if !reused {
                    return Err(GenerateError::NotReady(why));
                }
                let mut fresh = self.spawn_worker(model_hash, &mut loader)?;
                match run_generate(&mut fresh, &ask, self.settings.step_timeout) {
                    Ok(outcome) => {
                        self.workers.insert(model_hash, fresh);
                        Ok(outcome)
                    }
                    Err(WorkerCallError::Revoked(refusal)) => Err(GenerateError::Revoked(refusal)),
                    Err(WorkerCallError::RequestRefused(code)) => {
                        self.workers.insert(model_hash, fresh);
                        Err(GenerateError::RequestRefused(code))
                    }
                    Err(WorkerCallError::Died(why2)) => Err(GenerateError::NotReady(why2)),
                }
            }
        }
    }

    fn handle_talk(&mut self, asked: &Asked) -> Result<Ended, GenerateError> {
        if (asked.let_go)() {
            return Ok(Ended::Cancelled);
        }
        if asked.until.is_some_and(|until| Instant::now() >= until) {
            return Ok(Ended::NotServed(unserved_answer(Unserved::TimeSpent)));
        }
        let spec = self.launch_spec();
        match &mut self.device {
            Some(device) => device.talk(self.launcher.as_ref(), &spec, asked, || {
                self.settings.reserve(&self.release)
            }),
            None => Err(GenerateError::NotReady("no device worker is set".into())),
        }
    }

    fn stats(&self) -> PoolStats {
        let worker_pids = self
            .workers
            .iter()
            .filter(|(_, w)| w.channel.is_alive())
            .map(|(hash, w)| (*hash, (w.channel.process_id(), w.channel.guest_id())))
            .collect::<BTreeMap<_, _>>();
        PoolStats {
            prefills: PrefillStats {
                skipped_cold: self.prefills.prefills_skipped_cold,
                ..self.prefills
            },
            spawns: self.spawns,
            active_workers: worker_pids.len(),
            worker_pids,
            device: self
                .device
                .as_ref()
                .map(|device| device.stats.clone())
                .unwrap_or_default(),
        }
    }

    fn shutdown_all(&mut self) {
        while let Some(&hash) = self.workers.keys().next() {
            self.evict(WorkerKey::Model(hash));
        }
    }
}

fn supervisor_loop(rx: mpsc::Receiver<PoolCommand>, mut state: PoolState) {
    loop {
        // A quiet CUDA worker can die with no commands pending and idle unload disabled.
        // Bound how long that can strand its lease. CPU-only pools still sleep indefinitely.
        let watch = state.release.needs_cuda_lease()
            && (!state.workers.is_empty() || state.device.as_ref().is_some_and(Device::loaded));
        let next = match state.settings.idle_unload_timeout {
            None if watch => rx.recv_timeout(SWEEP_INTERVAL),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(timeout) => {
                let slice = timeout.min(SWEEP_INTERVAL).max(Duration::from_millis(10));
                rx.recv_timeout(slice)
            }
        };
        state.sweep_idle();
        match next {
            Ok(PoolCommand::TryPrefill {
                model_hash,
                scope_digest,
                prompt,
                reply,
            }) => {
                let _ = reply.send(state.handle_prefill(model_hash, scope_digest, prompt));
            }
            Ok(PoolCommand::Generate {
                model_hash,
                loader,
                ask,
                idle_timeout,
                reply,
            }) => {
                if let Some(timeout) = idle_timeout {
                    state.settings.idle_unload_timeout = timeout;
                    state.sweep_idle();
                }
                let result = state.handle_generate(model_hash, loader, ask);
                let _ = reply.send(result);
            }
            Ok(PoolCommand::SetDevice { load }) => {
                let device = Device::new(load, Arc::clone(&state.epoch));
                if state.device.replace(device).is_some() {
                    state.epoch.fetch_add(1, Ordering::Relaxed);
                }
            }
            Ok(PoolCommand::Talk {
                asked,
                idle_timeout,
                reply,
            }) => {
                if let Some(timeout) = idle_timeout {
                    state.settings.idle_unload_timeout = timeout;
                    state.sweep_idle();
                }
                let _ = reply.send(state.handle_talk(&asked));
            }
            Ok(PoolCommand::SetIdleTimeout { timeout, reply }) => {
                state.settings.idle_unload_timeout = timeout;
                state.sweep_idle();
                let _ = reply.send(());
            }
            Ok(PoolCommand::Evict { worker, reply }) => {
                let _ = reply.send(state.evict(worker));
            }
            Ok(PoolCommand::Stats { reply }) => {
                let _ = reply.send(state.stats());
            }
            #[cfg(test)]
            Ok(PoolCommand::IdleTimeout { reply }) => {
                let _ = reply.send(state.settings.idle_unload_timeout);
            }
            Ok(PoolCommand::GrantRevoked) => state.shutdown_all(),
            Ok(PoolCommand::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                state.shutdown_all();
                return;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

pub(super) fn map_start_refusal(refusal: Refusal) -> GenerateError {
    if refusal.word == CHILD_REVOKED {
        GenerateError::Revoked(refusal)
    } else {
        GenerateError::NotReady(refusal.why)
    }
}

fn map_io_refusal(refusal: Refusal) -> WorkerCallError {
    if refusal.word == CHILD_REVOKED {
        WorkerCallError::Revoked(refusal)
    } else {
        WorkerCallError::Died(refusal.why)
    }
}

fn spawn_and_qualify(
    launcher: &dyn WorkerLauncher,
    spec: &NativeLaunchSpec,
    pins: &NativePins,
    model_bytes: &[u8],
    timeout: Duration,
    lease: Option<GpuLease>,
) -> Result<ActiveWorker, GenerateError> {
    let pins_json = serde_json::to_value(pins)
        .map_err(|err| GenerateError::NotReady(format!("encode pins: {err}")))?;
    let mut channel = launcher
        .serve(spec, pins, model_bytes)
        .map_err(map_start_refusal)?;

    let hello_req = OutgoingFrame {
        v: SCHEMA_VERSION,
        op: "hello",
        request_id: 1,
        epoch: None,
        body: json!({}),
    };
    let hello_payload = serde_json::to_vec(&hello_req)
        .map_err(|err| GenerateError::NotReady(format!("encode hello: {err}")))?;
    channel
        .send_frame(&hello_payload)
        .map_err(map_start_refusal)?;
    let hello_raw = channel.recv_frame(timeout).map_err(map_start_refusal)?;
    let hello = decode_payload(&hello_raw)
        .ok_or_else(|| GenerateError::NotReady("worker hello is not codec v1".into()))?;
    let epoch = hello
        .epoch
        .clone()
        .filter(|e| !e.is_empty())
        .ok_or_else(|| GenerateError::NotReady("worker hello missing epoch".into()))?;
    if hello.op != "hello" || hello.request_id != 1 {
        return Err(GenerateError::NotReady(
            "unexpected worker frame during hello handshake".into(),
        ));
    }
    if !neon::hello_agrees(&hello.body, Some(&epoch), &pins_json, true) {
        return Err(GenerateError::NotReady(
            "worker hello identity disagreed with verified launch pins".into(),
        ));
    }

    let (probe_frame, probe_region) = qualification_frame(&hello.body, Some(TEXT_JSON), 2, 1)
        .ok_or_else(|| {
            GenerateError::NotReady("cannot build text_json qualification probe".into())
        })?;
    let probe_payload = serde_json::to_vec(&probe_frame)
        .map_err(|err| GenerateError::NotReady(format!("encode qualification probe: {err}")))?;
    channel
        .send_frame_with_region(&probe_payload, &probe_region)
        .map_err(map_start_refusal)?;

    let final_frame = recv_final_frame(channel.as_mut(), 2, &epoch, MAX_PROBE_EVENTS, timeout)
        .map_err(|err| match err {
            WorkerCallError::Revoked(refusal) => GenerateError::Revoked(refusal),
            WorkerCallError::RequestRefused(code) => {
                GenerateError::NotReady(format!("qualification probe refused: {code}"))
            }
            WorkerCallError::Died(why) => GenerateError::NotReady(why),
        })?;

    if judge_text(&hello.body, &pins_json, true, 2, &final_frame) != Readiness::Ready {
        return Err(GenerateError::NotReady(
            "worker qualification probe did not reach Ready".into(),
        ));
    }

    Ok(ActiveWorker {
        channel,
        _lease: lease,
        epoch,
        model_pin: pins.model.clone(),
        worker_json: hello.body["worker"].clone(),
        next_request_id: 3,
        next_buffer_id: 2,
        last_used: Instant::now(),
    })
}

fn recv_final_frame(
    channel: &mut dyn WorkerChannel,
    request_id: u64,
    epoch: &str,
    max_events: usize,
    timeout: Duration,
) -> Result<IncomingFrame, WorkerCallError> {
    for _ in 0..max_events {
        let raw = channel.recv_frame(timeout).map_err(map_io_refusal)?;
        let frame = decode_payload(&raw)
            .ok_or_else(|| WorkerCallError::Died("worker sent non-codec-v1 frame".into()))?;
        if frame.request_id != request_id || frame.epoch.as_deref() != Some(epoch) {
            return Err(WorkerCallError::Died(
                "worker frame request_id or epoch mismatch".into(),
            ));
        }
        match frame.op.as_str() {
            "accepted" | "admitted" | "first_token" | "token" => continue,
            "final" => return Ok(frame),
            "refused" => {
                return Err(WorkerCallError::RequestRefused(
                    refusal_code(&frame.body).to_string(),
                ));
            }
            other => {
                return Err(WorkerCallError::Died(format!(
                    "worker ended request unexpectedly with op {other}"
                )));
            }
        }
    }
    Err(WorkerCallError::Died(
        "worker exceeded event frame bound without final".into(),
    ))
}

fn run_generate(
    worker: &mut ActiveWorker,
    ask: &TextGenerateAsk,
    timeout: Duration,
) -> Result<TextGenerateOutcome, WorkerCallError> {
    let request_id = worker.next_request_id;
    worker.next_request_id = worker.next_request_id.saturating_add(1);
    let buffer_id = worker.next_buffer_id;
    worker.next_buffer_id = worker.next_buffer_id.saturating_add(1);

    let region = serde_json::to_vec(&json!({ "text": ask.text }))
        .map_err(|err| WorkerCallError::Died(format!("encode text_json region: {err}")))?;
    let mut params = Map::new();
    params.insert("temperature".into(), json!(ask.temperature));
    if let Some(top_k) = ask.top_k {
        params.insert("top_k".into(), json!(top_k));
    }
    if let Some(top_p) = ask.top_p {
        params.insert("top_p".into(), json!(top_p));
    }
    params.insert("max_tokens".into(), json!(ask.max_tokens));
    if let Some(seed) = ask.seed {
        params.insert("seed".into(), json!(seed));
    }

    let frame = OutgoingFrame {
        v: SCHEMA_VERSION,
        op: "generate",
        request_id,
        epoch: Some(&worker.epoch),
        body: json!({
            "input": text_input_region(buffer_id, region.len() as u64),
            "params": JsonValue::Object(params),
            "stream": false,
        }),
    };
    let payload = serde_json::to_vec(&frame)
        .map_err(|err| WorkerCallError::Died(format!("encode generate frame: {err}")))?;
    worker
        .channel
        .send_frame_with_region(&payload, &region)
        .map_err(map_io_refusal)?;

    let max_events = usize::try_from(ask.max_tokens.saturating_add(64))
        .unwrap_or(1024)
        .max(128);
    let final_frame = recv_final_frame(
        worker.channel.as_mut(),
        request_id,
        &worker.epoch,
        max_events,
        timeout,
    )?;

    let body = &final_frame.body;
    if !body["error"].is_null() {
        return Err(WorkerCallError::Died("worker returned final error".into()));
    }
    if body["model"].as_str() != Some(worker.model_pin.as_str()) {
        return Err(WorkerCallError::Died(
            "worker final model disagreed with launch pin".into(),
        ));
    }
    if body["message"]["role"] != "assistant" {
        return Err(WorkerCallError::Died(
            "worker final message role was not assistant".into(),
        ));
    }
    let text = body["message"]["content"]
        .as_str()
        .ok_or_else(|| WorkerCallError::Died("worker final missing string content".into()))?
        .to_string();
    let finish_str = body["finish_reason"]
        .as_str()
        .ok_or_else(|| WorkerCallError::Died("worker final missing finish_reason".into()))?;
    let finish = match finish_str {
        "stop" => TextFinish::Stop,
        "length" => TextFinish::Length,
        other => {
            return Err(WorkerCallError::Died(format!(
                "worker final unexpected finish_reason {other}"
            )));
        }
    };
    let Some([call]) = body["usage"]["inference_calls"]
        .as_array()
        .map(Vec::as_slice)
    else {
        return Err(WorkerCallError::Died(
            "worker final missing single inference_calls receipt".into(),
        ));
    };
    if call["worker"] != worker.worker_json || call["end_reason"] != body["finish_reason"] {
        return Err(WorkerCallError::Died(
            "worker final receipt disagreed with qualified worker identity".into(),
        ));
    }

    let prompt_tokens = body["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
    let completion_tokens = body["usage"]["completion_tokens"]
        .as_u64()
        .or_else(|| call["output_tokens"].as_u64())
        .unwrap_or(0);
    worker.last_used = Instant::now();
    Ok(TextGenerateOutcome {
        text,
        finish,
        prompt_tokens,
        completion_tokens,
    })
}

fn shutdown_worker(mut worker: ActiveWorker) {
    if !worker.channel.is_alive() {
        return;
    }
    let drain_id = worker.next_request_id;
    let shutdown_id = drain_id.saturating_add(1);
    let drain = OutgoingFrame {
        v: SCHEMA_VERSION,
        op: "drain",
        request_id: drain_id,
        epoch: Some(&worker.epoch),
        body: json!({}),
    };
    if let Ok(bytes) = serde_json::to_vec(&drain)
        && worker.channel.send_frame(&bytes).is_ok()
    {
        let _ = worker.channel.recv_frame(SHUTDOWN_FRAME_TIMEOUT);
    }
    let shutdown = OutgoingFrame {
        v: SCHEMA_VERSION,
        op: "shutdown",
        request_id: shutdown_id,
        epoch: Some(&worker.epoch),
        body: json!({}),
    };
    if let Ok(bytes) = serde_json::to_vec(&shutdown)
        && worker.channel.send_frame(&bytes).is_ok()
    {
        let _ = worker.channel.recv_frame(SHUTDOWN_FRAME_TIMEOUT);
        let _ = worker.channel.reap();
    }
}
