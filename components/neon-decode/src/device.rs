// SPDX-License-Identifier: Apache-2.0
//! Device-mode multi-model worker (`mode: "device"`, Answer 10).
//!
//! One supervised `neon-decode` process per device holding a thread-safe
//! registry of dynamically loaded models (`model.load`, `model.unload`,
//! `model.list`). Both `gpu_budget_bytes` and `pages` are optional at startup
//! and in `model.load` (omitted = what the device has). No eviction behind
//! the Engine's back; loads that exceed available memory are refused with
//! `insufficient_memory` carrying exact `asked`, `free`, and per-handle bytes.
//! No hard caps on loaded handles, sessions, probes, tasks, or `top_k`.

use crate::{
    backend::{self, Budget},
    exact_memory_wire,
    execution::{refuse_before_load, BackendRefusal, RequestedBackend},
    frame::{self, Frame, CHAT_JSON, EVAL_JSON, TEXT_JSON},
    identity,
    index_wire::{self, IndexRegistry, IndexSettings},
    nonce,
    prompt::Config,
    schedule::Scheduler,
    server::{private_dir, Peer},
    transport, Result,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::server::same_user;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
};

#[cfg(any(feature = "keepsake", feature = "qwen35"))]
use crate::{backend::PAGE, eval, frame::SNAPSHOT_V1, schedule::Work};
#[cfg(any(feature = "keepsake", feature = "qwen35"))]
use std::time::Instant;

#[cfg(any(feature = "keepsake", feature = "qwen35"))]
use crate::{
    backend::TokenMix,
    exact_memory::{ModeError, Vocab},
    exact_memory_wire::{MemoryRound, BINDING},
    index_wire::RoundCancel,
};
#[cfg(any(feature = "keepsake", feature = "qwen35"))]
use std::sync::OnceLock;
#[cfg(feature = "qwen35")]
use crate::exact_memory_wire::SessionBinding;

#[cfg(feature = "qwen35")]
use crate::{
    backend::{complete_mixed, DecodeBackend},
    ids_sha256,
    prompt::Prompt,
    qwen35::{Cache as QwenCache, LoadError, Qwen35},
    schedule::Ticket,
    session::{self, Branch, Sessions},
};

/// Structured wire refusal. Plain codes serialize as `{"code": c, "message": c}`
/// identically to Stage 1.1; structured refusals (`insufficient_memory`,
/// `pin_mismatch`, `model_busy`) attach the exact diagnostic fields.
#[derive(Debug)]
pub struct Refusal {
    pub body: Value,
}

impl Refusal {
    pub fn code(code: &str) -> Self {
        Self {
            body: json!({"code": code, "message": code}),
        }
    }
    pub fn with_body(body: Value) -> Self {
        Self { body }
    }
    /// `{"code": code, "message": code, "detail": detail}`: the plain code the
    /// host matches on, and the reason for a person.
    pub fn with_detail(code: &str, detail: &str) -> Self {
        Self::with_body(json!({"code": code, "message": code, "detail": detail}))
    }
}

/// The wire form of a backend refusal: its code, and its reason as `detail`.
fn backend_refusal(refusal: BackendRefusal) -> Refusal {
    match refusal.detail() {
        Some(detail) => Refusal::with_detail(refusal.code(), detail),
        None => Refusal::code(refusal.code()),
    }
}

impl From<String> for Refusal {
    fn from(code: String) -> Self {
        Self {
            body: json!({"code": code, "message": code}),
        }
    }
}

impl From<&str> for Refusal {
    fn from(code: &str) -> Self {
        Self::code(code)
    }
}

#[derive(Default)]
pub struct ActiveTracker {
    in_flight: Mutex<usize>,
    drained: Condvar,
    cancelled: AtomicBool,
}

impl ActiveTracker {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn cancel(&self) -> usize {
        let n = self.in_flight.lock().unwrap();
        self.cancelled.store(true, Ordering::Release);
        *n
    }
    pub fn count(&self) -> usize {
        *self.in_flight.lock().unwrap()
    }
    pub fn wait_drained(&self) {
        let mut n = self.in_flight.lock().unwrap();
        while *n > 0 {
            n = self.drained.wait(n).unwrap();
        }
    }
}

#[cfg(any(feature = "keepsake", feature = "qwen35"))]
pub struct ActiveGuard {
    slot: Option<Arc<ModelSlot>>,
    tracker: Arc<ActiveTracker>,
}

#[cfg(any(feature = "keepsake", feature = "qwen35"))]
impl ActiveGuard {
    fn enter(slot: Arc<ModelSlot>) -> std::result::Result<Self, Refusal> {
        let tracker = Arc::clone(&slot.active);
        let mut n = tracker.in_flight.lock().unwrap();
        if tracker.is_cancelled() {
            return Err(Refusal::code("model_unloading"));
        }
        *n += 1;
        drop(n);
        Ok(Self {
            slot: Some(slot),
            tracker,
        })
    }

    fn slot(&self) -> &Arc<ModelSlot> {
        self.slot.as_ref().unwrap()
    }

    fn cancelled(&self) -> bool {
        self.tracker.is_cancelled()
    }
}

#[cfg(any(feature = "keepsake", feature = "qwen35"))]
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        // Release the handle reference before signalling `drained` so
        // `model.unload` holds the final Arc and frees weights synchronously.
        self.slot = None;
        let mut n = self.tracker.in_flight.lock().unwrap();
        *n -= 1;
        if *n == 0 {
            self.tracker.drained.notify_all();
        }
    }
}

pub enum LoadedEngine {
    #[cfg(feature = "keepsake")]
    Keepsake(crate::keepsake::Keepsake),
    #[cfg(feature = "qwen35")]
    Qwen35 {
        device: Qwen35,
        prompt: Prompt,
        sessions: Mutex<Sessions<QwenCache>>,
    },
    #[cfg(not(any(feature = "keepsake", feature = "qwen35")))]
    _Unavailable(std::convert::Infallible),
}

pub struct ModelSlot {
    handle: String,
    model_digest: String,
    input_encodings: Vec<&'static str>,
    identity: Value,
    /// How the model runs, fixed at load: reported beside `identity`.
    execution: Value,
    worker: Value,
    engine: LoadedEngine,
    resident_bytes: u64,
    reserved_pages: usize,
    budget: Arc<Budget>,
    #[cfg(feature = "qwen35")]
    prefill: Mutex<()>,
    active: Arc<ActiveTracker>,
    /// The exact memory's table of token bytes, built at the first request of the mode on this model and
    /// shared by every round after it (rule page 4.4: once per model, never per round).
    #[cfg(any(feature = "keepsake", feature = "qwen35"))]
    memory_vocab: OnceLock<std::result::Result<Arc<Vocab>, ModeError>>,
}

impl ModelSlot {
    /// The model's table of token bytes; `unsupported_mode`, naming why, for a tokenizer that cannot give a
    /// token's bytes in mid-sequence context (answer 29, N3 a).
    #[cfg(any(feature = "keepsake", feature = "qwen35"))]
    fn memory_vocab(&self) -> std::result::Result<Arc<Vocab>, Refusal> {
        let built = self.memory_vocab.get_or_init(|| match &self.engine {
            #[cfg(feature = "keepsake")]
            LoadedEngine::Keepsake(ks) => ks.exact_memory_vocab().map(Arc::new),
            #[cfg(feature = "qwen35")]
            LoadedEngine::Qwen35 { prompt, .. } => Vocab::from_prompt(prompt).map(Arc::new),
        });
        built.clone().map_err(|error| exact_memory_wire::mode_refusal(&error))
    }

    fn session_count(&self) -> usize {
        match &self.engine {
            #[cfg(feature = "keepsake")]
            LoadedEngine::Keepsake(_) => 0,
            #[cfg(feature = "qwen35")]
            LoadedEngine::Qwen35 { sessions, .. } => sessions.lock().unwrap().count(),
            #[cfg(not(any(feature = "keepsake", feature = "qwen35")))]
            LoadedEngine::_Unavailable(n) => match *n {},
        }
    }

    fn drop_all_sessions(&self) -> Vec<crate::session::Reply> {
        match &self.engine {
            #[cfg(feature = "keepsake")]
            LoadedEngine::Keepsake(_) => Vec::new(),
            #[cfg(feature = "qwen35")]
            LoadedEngine::Qwen35 { sessions, .. } => sessions.lock().unwrap().drop_all(),
            #[cfg(not(any(feature = "keepsake", feature = "qwen35")))]
            LoadedEngine::_Unavailable(n) => match *n {},
        }
    }

    #[cfg(any(feature = "keepsake", feature = "qwen35"))]
    fn region_limit(&self, per_token: usize) -> usize {
        match self.budget.limit() {
            None => usize::MAX,
            Some(pages) => pages
                .saturating_mul(PAGE)
                .saturating_mul(per_token)
                .saturating_add(1 << 20),
        }
    }

    fn list_entry(&self) -> Value {
        json!({
            "handle": self.handle,
            "model": self.model_digest,
            "input_encodings": self.input_encodings,
            "identity": self.identity,
            "execution": self.execution,
            "worker": self.worker,
            "sessions": self.session_count(),
            "in_flight": self.active.count(),
            "gpu_bytes": self.resident_bytes,
            "cache_pages": self.budget.used(),
        })
    }
}

struct Registry {
    models: BTreeMap<String, Arc<ModelSlot>>,
    used_bytes: u64,
    reserved_pages: usize,
}

#[cfg(any(feature = "keepsake", feature = "qwen35"))]
impl Registry {
    fn loaded_handles_summary(&self) -> Value {
        Value::Array(
            self.models
                .values()
                .map(|slot| {
                    json!({
                        "handle": slot.handle,
                        "gpu_bytes": slot.resident_bytes,
                        "cache_pages": slot.budget.used(),
                    })
                })
                .collect(),
        )
    }
}

pub struct DeviceServer {
    worker: Value,
    epoch: String,
    gpu_budget_bytes: u64,
    gpu_budget_configured: bool,
    device_budget: Arc<Budget>,
    #[cfg(feature = "qwen35")]
    packed_bytes_at_most: usize,
    registry: Mutex<Registry>,
    /// Every vault's staged index files and generations (wire v3.4).
    index: Arc<IndexRegistry>,
    scheduler: Arc<Scheduler>,
    stop: AtomicBool,
}

#[cfg(all(feature = "keepsake", feature = "qwen35"))]
fn sniff_gguf_encoding(file: &File) -> &'static str {
    use std::os::unix::fs::FileExt;
    let mut buf = vec![0u8; 65536];
    let n = file.read_at(&mut buf, 0).unwrap_or(0);
    let head = &buf[..n];
    // Look for the GGUF `general.architecture` metadata string value "qwen35".
    if head.windows(6).any(|w| w == b"qwen35") {
        CHAT_JSON
    } else {
        TEXT_JSON
    }
}

fn flag(value: Option<&Value>) -> std::result::Result<bool, Refusal> {
    value.map_or(Ok(false), |v| {
        v.as_bool().ok_or_else(|| Refusal::code("invalid_request"))
    })
}

#[cfg(any(feature = "keepsake", feature = "qwen35"))]
fn read_input(
    body: &Value,
    fd: Option<File>,
    encoding: &str,
    limit: usize,
) -> std::result::Result<Vec<u8>, Refusal> {
    let n = frame::region_len(&body["input"], encoding).map_err(Refusal::from)?;
    let file = fd.ok_or_else(|| Refusal::code("invalid_input"))?;
    if encoding == SNAPSHOT_V1 {
        let meta = file.metadata().map_err(|_| Refusal::code("invalid_input"))?;
        if !meta.is_file() || meta.len() != n as u64 {
            return Err(Refusal::code("invalid_input"));
        }
    }
    transport::read_region(file, n, limit).map_err(|_| Refusal::code("invalid_input"))
}

#[cfg(feature = "qwen35")]
fn parse_chat(bytes: &[u8]) -> std::result::Result<Value, Refusal> {
    let chat: Value = serde_json::from_slice(bytes).map_err(|_| Refusal::code("invalid_input"))?;
    if !chat["messages"].is_array()
        || chat
            .as_object()
            .ok_or_else(|| Refusal::code("invalid_input"))?
            .keys()
            .any(|key| !matches!(key.as_str(), "messages" | "tools"))
        || (!chat["tools"].is_null() && !chat["tools"].is_array())
    {
        return Err(Refusal::code("invalid_input"));
    }
    Ok(chat)
}

pub(crate) fn eval_capability() -> Value {
    json!({
        "op": "eval.run",
        "input_encoding": EVAL_JSON,
        "logits_modes": ["top_k", "full"],
        "full_encoding": frame::LOGITS_F32,
        "top_k_max": null,
        "teacher_force_ids": true,
        "score_ids": true,
        "lse_dtype": "f64",
        "logits_dtype": "f32",
        "logits_stage": "pre_sample",
    })
}

impl DeviceServer {
    pub fn new(c: &Config) -> Result<Self> {
        Self::with_index_settings(c, IndexSettings::default())
    }

    /// A device server whose exact index runs with `index` (the `index` object of its configuration).
    pub fn with_index_settings(c: &Config, index: IndexSettings) -> Result<Self> {
        if !c.is_device_mode()? {
            return Err("expected mode: device".into());
        }
        let device_budget = c.budget()?;
        let packed_bytes_at_most = c.packed_bytes_at_most()?;
        #[cfg(not(feature = "qwen35"))]
        let _ = packed_bytes_at_most;
        let (gpu_budget_bytes, gpu_budget_configured) = match c.gpu_budget_bytes {
            Some(cap) => (cap, true),
            None => (backend::device_memory_bytes(), false),
        };
        let epoch = nonce()?;
        let worker = identity::device_worker(&epoch)?;
        Ok(Self {
            worker,
            epoch,
            gpu_budget_bytes,
            gpu_budget_configured,
            device_budget,
            #[cfg(feature = "qwen35")]
            packed_bytes_at_most,
            registry: Mutex::new(Registry {
                models: BTreeMap::new(),
                used_bytes: 0,
                reserved_pages: 0,
            }),
            index: IndexRegistry::new(index),
            scheduler: Arc::new(Scheduler::default()),
            stop: AtomicBool::new(false),
        })
    }

    fn stats_locked(&self, reg: &Registry) -> Value {
        let mut cache_pages = self.device_budget.used();
        for slot in reg.models.values() {
            if !Arc::ptr_eq(&slot.budget, &self.device_budget) {
                cache_pages = cache_pages.saturating_add(slot.budget.used());
            }
        }
        let free = self.gpu_budget_bytes.saturating_sub(reg.used_bytes);
        json!({
            "gpu_bytes": reg.used_bytes,
            "gpu_budget_bytes": self.gpu_budget_bytes,
            "gpu_free_bytes": free,
            "gpu_budget_configured": self.gpu_budget_configured,
            "cache_pages": cache_pages,
            "pages_limit": self.device_budget.limit(),
            "loaded_models": reg.models.len(),
        })
    }

    fn stats(&self) -> Value {
        let reg = self.registry.lock().unwrap();
        self.stats_locked(&reg)
    }

    fn compiled_encodings() -> Vec<&'static str> {
        #[allow(unused_mut)]
        let mut out = Vec::new();
        #[cfg(feature = "keepsake")]
        out.push(TEXT_JSON);
        #[cfg(feature = "qwen35")]
        out.push(CHAT_JSON);
        out
    }

    fn hello(&self) -> Value {
        let reg = self.registry.lock().unwrap();
        let models: Vec<Value> = reg.models.values().map(|s| s.list_entry()).collect();
        let stats = self.stats_locked(&reg);
        drop(reg);
        #[allow(unused_mut)]
        let mut hello = json!({
            "schema": 1,
            "mode": "device",
            "model": null,
            "models": models,
            "worker": self.worker,
            "epoch": self.epoch,
            "versions": {
                "neon-decode": env!("CARGO_PKG_VERSION"),
                "kernel": self.worker["identity"]["library_version"],
            },
            "stats": stats,
            "capabilities": {
                "ops": [
                    "hello", "generate", "eval.run", "cancel", "stats",
                    "drain", "shutdown", "model.load", "model.unload", "model.list"
                ],
                "models": {
                    "dynamic": true,
                    "ops": ["model.load", "model.unload", "model.list"],
                },
                "eval": eval_capability(),
                "input_encodings": Self::compiled_encodings(),
                "stream": true,
                "tool_calls": false,
                "token_ids": true,
                "drafting": {"kinds": []},
                "scheduling": {"minor": 3, "policy": "fifo", "chunked_prefill": false, "update": false},
                "index": index_wire::capability(),
            },
        });
        #[cfg(any(feature = "keepsake", feature = "qwen35"))]
        {
            hello["capabilities"]["exact_memory"] = exact_memory_wire::capability();
        }
        #[cfg(feature = "qwen35")]
        {
            hello["capabilities"]["sessions"] = json!({
                "minor": 2,
                "ops": session::OPS,
                "snapshot": {
                    "schema": 1,
                    "encoding": SNAPSHOT_V1,
                    "hash": "sha256",
                    "state_kinds": ["tokens-replay"],
                },
            });
        }
        hello
    }

    pub fn serve(self, socket: &Path) -> Result<()> {
        private_dir(socket)?;
        let listener = UnixListener::bind(socket).map_err(|e| e.to_string())?;
        fs::set_permissions(socket, fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
        use std::io::Write;
        let mut ready = std::io::stdout();
        writeln!(&mut ready, "ready")
            .and_then(|_| ready.flush())
            .map_err(|e| e.to_string())?;
        let server = Arc::new(self);
        let result = loop {
            let (stream, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => break Err(e.to_string()),
            };
            if server.stop.load(Ordering::Acquire) {
                break Ok(());
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            if !same_user(&stream) {
                continue;
            }
            let worker = server.clone();
            let path = socket.to_path_buf();
            thread::spawn(move || worker.connection(stream, path));
        };
        let _ = fs::remove_file(socket);
        result
    }

    fn connection(self: Arc<Self>, stream: UnixStream, path: PathBuf) {
        let Ok(writer) = stream.try_clone() else { return };
        let peer = Arc::new(Peer {
            writer: Mutex::new(writer),
            epoch: self.epoch.clone(),
            calls: Mutex::new(HashMap::new()),
        });
        while let Ok(Some(received)) = transport::recv_with_descriptors(&stream) {
            let transport::Received { frame: mut f, mut files, truncated } = received;
            if f.body.is_null() {
                f.body = json!({});
            }
            if !f.body.is_object() || f.epoch.as_ref().is_some_and(|e| !crate::hex(e, 32)) {
                break;
            }
            let id = f.request_id;
            // `index.stage` and `index.attach` carry up to 64 descriptors (wire v3.2); every other operation
            // keeps one, and a frame over that ends the connection as before.
            let allowed = if index_wire::carries_index_files(&f.op) {
                transport::MAX_FDS_PER_FRAME
            } else {
                1
            };
            if truncated || files.len() > allowed {
                if allowed == 1 {
                    break;
                }
                let carried = match truncated {
                    true => format!("more than {}", files.len()),
                    false => files.len().to_string(),
                };
                drop(files);
                let refusal = Refusal::with_detail(
                    "invalid_input",
                    &format!(
                        "the frame carried {carried} descriptors, over max_fds_per_frame {allowed}; \
                         all are closed"
                    ),
                );
                if peer.refuse(id, &refusal).is_err() {
                    break;
                }
                continue;
            }
            let result = if index_wire::is_index_op(&f.op) {
                self.dispatch_index(&peer, f, files)
            } else {
                self.dispatch(&peer, &path, f, files.pop())
            };
            if let Err(refusal) = result {
                if peer.refuse(id, &refusal).is_err() {
                    break;
                }
            }
            if self.stop.load(Ordering::Acquire) {
                break;
            }
        }
        peer.cancel_all();
    }

    fn resolve_model(&self, body: &Value) -> std::result::Result<Arc<ModelSlot>, Refusal> {
        let reg = self.registry.lock().unwrap();
        let explicit = match body.get("model") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| Refusal::code("invalid_request"))?,
            ),
        };
        match explicit {
            Some(name) => {
                if let Some(slot) = reg.models.get(name) {
                    return Ok(Arc::clone(slot));
                }
                // Also allow matching exact model digest when unambiguous.
                let mut matches = reg.models.values().filter(|s| s.model_digest == name);
                if let Some(first) = matches.next() {
                    if matches.next().is_none() {
                        return Ok(Arc::clone(first));
                    }
                    return Err(Refusal::code("model_required"));
                }
                Err(Refusal::code("unknown_model"))
            }
            None => match reg.models.len() {
                0 => Err(Refusal::code("no_model_loaded")),
                1 => Ok(Arc::clone(reg.models.values().next().unwrap())),
                _ => Err(Refusal::code("model_required")),
            },
        }
    }

    #[cfg(any(feature = "keepsake", feature = "qwen35"))]
    fn insufficient_memory(
        &self,
        reg: &Registry,
        asked: u64,
        asked_pages: Option<usize>,
    ) -> Refusal {
        let free = self.gpu_budget_bytes.saturating_sub(reg.used_bytes);
        let mut body = json!({
            "code": "insufficient_memory",
            "message": "insufficient_memory",
            "asked": asked,
            "free": free,
            "budget": self.gpu_budget_bytes,
            "used": reg.used_bytes,
            "loaded_handles": reg.loaded_handles_summary(),
        });
        if let (Some(req_p), Some(limit)) = (asked_pages, self.device_budget.limit()) {
            body["asked_pages"] = json!(req_p);
            body["free_pages"] = json!(limit.saturating_sub(reg.reserved_pages));
            body["pages_limit"] = json!(limit);
        }
        Refusal::with_body(body)
    }

    fn model_list(&self) -> Value {
        let reg = self.registry.lock().unwrap();
        let models: Vec<Value> = reg.models.values().map(|s| s.list_entry()).collect();
        let stats = self.stats_locked(&reg);
        json!({"models": models, "stats": stats})
    }

    fn model_load(&self, body: &Value, fd: Option<File>) -> std::result::Result<Value, Refusal> {
        let obj = body
            .as_object()
            .ok_or_else(|| Refusal::code("invalid_request"))?;
        for key in obj.keys() {
            if !matches!(
                key.as_str(),
                "handle"
                    | "input_encoding"
                    | "pages"
                    | "gpu_budget_bytes"
                    | "backend"
                    | "pins"
                    | "observe_only"
            ) {
                return Err(Refusal::code("invalid_request"));
            }
        }
        let observe_only = flag(obj.get("observe_only"))?;
        let req_handle = match obj.get("handle") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| Refusal::code("invalid_request"))?
                    .to_owned(),
            ),
        };
        let req_pages = match obj.get("pages") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let n = v
                    .as_u64()
                    .and_then(|x| usize::try_from(x).ok())
                    .filter(|&x| x > 0)
                    .ok_or_else(|| Refusal::code("invalid_request"))?;
                Some(n)
            }
        };
        let req_budget_bytes = match obj.get("gpu_budget_bytes") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_u64()
                    .ok_or_else(|| Refusal::code("invalid_request"))?,
            ),
        };
        let backend = match obj.get("backend") {
            None | Some(Value::Null) => "auto",
            Some(v) => v
                .as_str()
                .ok_or_else(|| Refusal::code("invalid_request"))?,
        };
        // A request this build can never run (a name that is not a backend,
        // `cuda`, `metal` without Metal) is refused before the descriptor is
        // looked at. The keepsake refusal of `metal` below is reached only on
        // builds that have Metal.
        let requested = RequestedBackend::parse(backend).map_err(backend_refusal)?;
        refuse_before_load(requested).map_err(backend_refusal)?;
        let req_encoding = match obj.get("input_encoding") {
            None | Some(Value::Null) => None,
            Some(v) => match v.as_str() {
                Some(TEXT_JSON) => Some(TEXT_JSON),
                Some(CHAT_JSON) => Some(CHAT_JSON),
                Some(_) => return Err(Refusal::code("unsupported_encoding")),
                None => return Err(Refusal::code("invalid_request")),
            },
        };
        let pins = obj.get("pins").cloned().unwrap_or(Value::Null);
        let file = fd.ok_or_else(|| Refusal::code("invalid_input"))?;
        let file_len =
            transport::check_model_fd(&file).map_err(|_| Refusal::code("invalid_input"))?;

        #[cfg(not(any(feature = "keepsake", feature = "qwen35")))]
        {
            let _ = (
                observe_only,
                req_handle,
                req_pages,
                req_budget_bytes,
                req_encoding,
                pins,
                file_len,
            );
            Err(Refusal::code("unsupported_encoding"))
        }

        #[cfg(any(feature = "keepsake", feature = "qwen35"))]
        {
            let encoding = match req_encoding {
                Some(e) => e,
                None => {
                    if pins.get("library_version").and_then(Value::as_str)
                        == Some(identity::QWEN35_VERSION)
                        || pins
                            .get("template")
                            .and_then(Value::as_str)
                            .is_some_and(|s| s.starts_with("mini:"))
                    {
                        CHAT_JSON
                    } else if pins.get("library_version").and_then(Value::as_str)
                        == Some("keepsake-f32/1")
                        || pins.get("template").and_then(Value::as_str) == Some("none")
                    {
                        TEXT_JSON
                    } else {
                        #[cfg(all(feature = "keepsake", feature = "qwen35"))]
                        {
                            sniff_gguf_encoding(&file)
                        }
                        #[cfg(all(feature = "keepsake", not(feature = "qwen35")))]
                        {
                            TEXT_JSON
                        }
                        #[cfg(all(not(feature = "keepsake"), feature = "qwen35"))]
                        {
                            CHAT_JSON
                        }
                    }
                }
            };

            // Fail fast on handle collision or insufficient memory before heavy load.
            if !observe_only {
                let reg = self.registry.lock().unwrap();
                if let Some(ref h) = req_handle {
                    if reg.models.contains_key(h) {
                        return Err(Refusal::code("handle_exists"));
                    }
                }
                if let (Some(req_p), Some(limit)) = (req_pages, self.device_budget.limit()) {
                    if reg.reserved_pages.saturating_add(req_p) > limit {
                        return Err(self.insufficient_memory(&reg, file_len, Some(req_p)));
                    }
                }
                let free = self.gpu_budget_bytes.saturating_sub(reg.used_bytes);
                if file_len > free || req_budget_bytes.is_some_and(|cap| file_len > cap) {
                    return Err(self.insufficient_memory(&reg, file_len, req_pages));
                }
            }

            let slot_budget = match req_pages {
                Some(n) => Budget::new(n),
                None => Arc::clone(&self.device_budget),
            };

            // Load, hash, and parse outside the registry mutex.
            let (engine, observed, execution, resident_bytes, input_encodings): (
                LoadedEngine,
                Value,
                Value,
                u64,
                Vec<&'static str>,
            ) = match encoding {
                #[cfg(feature = "keepsake")]
                TEXT_JSON => {
                    if backend == "metal" {
                        return Err(backend_refusal(BackendRefusal::Unsupported(
                            crate::execution::KEEPSAKE_CPU_ONLY.to_owned(),
                        )));
                    }
                    let prefer_sha256 = pins
                        .get("model")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.starts_with("sha256:"));
                    let ks = crate::keepsake::Keepsake::load_unverified(file, prefer_sha256)
                        .map_err(|_| Refusal::code("invalid_input"))?;
                    let obs = ks.observed().map_err(|_| Refusal::code("invalid_input"))?;
                    let execution = ks.execution();
                    let bytes = ks.resident_bytes();
                    (LoadedEngine::Keepsake(ks), obs, execution, bytes, vec![TEXT_JSON])
                }
                #[cfg(feature = "qwen35")]
                CHAT_JSON => {
                    let (dev, prompt) =
                        Qwen35::try_load_with_options(file, backend, self.packed_bytes_at_most)
                            .map_err(|e| match e {
                                LoadError::Backend(refusal) => backend_refusal(refusal),
                                LoadError::Model(_) => Refusal::code("invalid_input"),
                            })?;
                    let obs = identity::observed(&dev, &prompt)
                        .map_err(|_| Refusal::code("invalid_input"))?;
                    let execution = dev.execution();
                    let bytes = dev.resident_bytes();
                    let compat = session::compatibility(&obs, &dev);
                    let sessions = Mutex::new(Sessions::new(Arc::clone(&slot_budget), compat));
                    (
                        LoadedEngine::Qwen35 {
                            device: dev,
                            prompt,
                            sessions,
                        },
                        obs,
                        execution,
                        bytes,
                        vec![CHAT_JSON],
                    )
                }
                _ => {
                    let _ = (&file, &slot_budget);
                    return Err(Refusal::code("unsupported_encoding"));
                }
            };

            if observe_only {
                let model_digest = observed["model"].clone();
                drop(engine);
                return Ok(json!({
                    "observe_only": true,
                    "model": model_digest,
                    "input_encodings": input_encodings,
                    "identity": observed,
                    "execution": execution,
                    "gpu_bytes": resident_bytes,
                    "stats": self.stats(),
                }));
            }

            // Verify pins BEFORE publishing the handle into the registry.
            if !pins.is_object() {
                drop(engine);
                return Err(Refusal::with_body(json!({
                    "code": "pin_mismatch",
                    "message": "pin_mismatch",
                    "detail": "missing pins object",
                })));
            }
            if let Err(detail) = identity::verify(&pins, &observed) {
                drop(engine);
                return Err(Refusal::with_body(json!({
                    "code": "pin_mismatch",
                    "message": "pin_mismatch",
                    "detail": detail,
                })));
            }

            let model_epoch = nonce().map_err(Refusal::from)?;
            let mut id_with_epoch = observed;
            id_with_epoch["backend_epoch"] = json!(model_epoch);
            let worker = identity::make_worker(&id_with_epoch);
            let model_digest = id_with_epoch["model"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let handle = req_handle.unwrap_or_else(|| format!("m-{}", &model_epoch[..12]));

            let mut reg = self.registry.lock().unwrap();
            if reg.models.contains_key(&handle) {
                drop(reg);
                drop(engine);
                return Err(Refusal::code("handle_exists"));
            }
            if let (Some(req_p), Some(limit)) = (req_pages, self.device_budget.limit()) {
                if reg.reserved_pages.saturating_add(req_p) > limit {
                    let refusal = self.insufficient_memory(&reg, resident_bytes, Some(req_p));
                    drop(reg);
                    drop(engine);
                    return Err(refusal);
                }
            }
            let free = self.gpu_budget_bytes.saturating_sub(reg.used_bytes);
            if resident_bytes > free || req_budget_bytes.is_some_and(|cap| resident_bytes > cap) {
                let refusal = self.insufficient_memory(&reg, resident_bytes, req_pages);
                drop(reg);
                drop(engine);
                return Err(refusal);
            }

            let slot = Arc::new(ModelSlot {
                handle: handle.clone(),
                model_digest: model_digest.clone(),
                input_encodings: input_encodings.clone(),
                identity: id_with_epoch.clone(),
                execution: execution.clone(),
                worker: worker.clone(),
                engine,
                resident_bytes,
                reserved_pages: req_pages.unwrap_or(0),
                budget: slot_budget,
                #[cfg(feature = "qwen35")]
                prefill: Mutex::new(()),
                active: Arc::new(ActiveTracker::default()),
                #[cfg(any(feature = "keepsake", feature = "qwen35"))]
                memory_vocab: OnceLock::new(),
            });
            reg.used_bytes = reg.used_bytes.saturating_add(resident_bytes);
            reg.reserved_pages = reg.reserved_pages.saturating_add(req_pages.unwrap_or(0));
            reg.models.insert(handle.clone(), slot);
            let stats = self.stats_locked(&reg);
            drop(reg);

            Ok(json!({
                "handle": handle,
                "model": model_digest,
                "input_encodings": input_encodings,
                "identity": id_with_epoch,
                "execution": execution,
                "worker": worker,
                "gpu_bytes": resident_bytes,
                "stats": stats,
            }))
        }
    }

    fn model_unload(&self, body: &Value) -> std::result::Result<Value, Refusal> {
        let obj = body
            .as_object()
            .ok_or_else(|| Refusal::code("invalid_request"))?;
        for key in obj.keys() {
            if !matches!(key.as_str(), "handle" | "force") {
                return Err(Refusal::code("invalid_request"));
            }
        }
        let handle = obj
            .get("handle")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Refusal::code("invalid_request"))?;
        let force = flag(obj.get("force"))?;

        let (slot, cancelled_calls, dropped_sessions, session_releases) = {
            let mut reg = self.registry.lock().unwrap();
            let Some(slot) = reg.models.get(handle) else {
                return Err(Refusal::code("unknown_model"));
            };
            let in_flight = slot.active.count();
            let sessions = slot.session_count();
            if !force && (in_flight > 0 || sessions > 0) {
                return Err(Refusal::with_body(json!({
                    "code": "model_busy",
                    "message": "model_busy",
                    "handle": handle,
                    "in_flight": in_flight,
                    "sessions": sessions,
                })));
            }
            let slot = reg.models.remove(handle).unwrap();
            let cancelled = slot.active.cancel();
            let releases = slot.drop_all_sessions();
            let dropped = releases.len();
            (slot, cancelled, dropped, releases)
        };

        // Wait outside the registry mutex for all sessions and in-flight calls to unwind.
        for r in &session_releases {
            r.wait_for_release();
        }
        slot.active.wait_drained();

        let freed_bytes = slot.resident_bytes;
        let freed_pages = slot.reserved_pages;
        // Drop the final Arc synchronously so buffers are released before replying.
        drop(slot);

        let stats = {
            let mut reg = self.registry.lock().unwrap();
            reg.used_bytes = reg.used_bytes.saturating_sub(freed_bytes);
            reg.reserved_pages = reg.reserved_pages.saturating_sub(freed_pages);
            self.stats_locked(&reg)
        };

        let mut reply = json!({
            "handle": handle,
            "unloaded": true,
            "stats": stats,
        });
        if force {
            reply["forced"] = json!(true);
            reply["cancelled_calls"] = json!(cancelled_calls);
            reply["dropped_sessions"] = json!(dropped_sessions);
        }
        Ok(reply)
    }

    /// The four operations of the exact index (wire v3.4). A refused stage or attach has closed every
    /// descriptor of its frame and mapped nothing; a detach that must wait for running rounds answers from
    /// a thread of its own, so this connection keeps reading frames meanwhile.
    fn dispatch_index(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        f: Frame,
        files: Vec<File>,
    ) -> std::result::Result<(), Refusal> {
        let op = f.op.as_str();
        let id = f.request_id;
        if f.epoch.as_ref() != Some(&self.epoch) {
            return Err(Refusal::code("epoch_mismatch"));
        }
        if !files.is_empty() && !index_wire::carries_index_files(op) {
            return Err(Refusal::code("invalid_input"));
        }
        let reply = match op {
            "index.stage" => self.index.stage(&f.body, files)?,
            "index.attach" => self.index.attach(&f.body, files)?,
            "index.list" => self.index.list(&f.body)?,
            "index.detach" => {
                let drain = self.index.detach(&f.body)?;
                if drain.must_wait() {
                    let peer = Arc::clone(peer);
                    thread::spawn(move || {
                        let body = drain.finish();
                        let _ = peer.reply("index.detach", id, body);
                    });
                    return Ok(());
                }
                drain.finish()
            }
            _ => return Err(Refusal::code("unknown_op")),
        };
        peer.reply(op, id, reply).map_err(Refusal::from)
    }

    fn dispatch(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        path: &Path,
        f: Frame,
        fd: Option<File>,
    ) -> std::result::Result<(), Refusal> {
        let op = f.op.as_str();
        let id = f.request_id;
        let needs_epoch = matches!(
            op,
            "generate" | "eval.run" | "model.load" | "model.unload" | "model.list"
        ) || op.starts_with("session.");
        if needs_epoch && f.epoch.as_ref() != Some(&self.epoch) {
            return Err(Refusal::code("epoch_mismatch"));
        }
        let allows_fd = matches!(
            op,
            "generate"
                | "eval.run"
                | "model.load"
                | "session.generate"
                | "session.fork"
                | "session.append"
                | "session.import"
        );
        if fd.is_some() && !allows_fd {
            return Err(Refusal::code("invalid_input"));
        }

        match op {
            "hello" => peer.reply(op, id, self.hello()).map_err(Refusal::from),
            "stats" => peer.reply(op, id, self.stats()).map_err(Refusal::from),
            "cancel" => peer.cancel(id).map_err(Refusal::from),
            "drain" => {
                self.scheduler.drain();
                peer.reply("drained", id, json!({"drained": true}))
                    .map_err(Refusal::from)
            }
            "shutdown" => {
                peer.reply("shutdown", id, json!({}))
                    .map_err(Refusal::from)?;
                self.stop.store(true, Ordering::Release);
                let _ = UnixStream::connect(path);
                Ok(())
            }
            "model.load" => {
                let reply = self.model_load(&f.body, fd)?;
                peer.reply(op, id, reply).map_err(Refusal::from)
            }
            "model.unload" => {
                let reply = self.model_unload(&f.body)?;
                peer.reply(op, id, reply).map_err(Refusal::from)
            }
            "model.list" => peer.reply(op, id, self.model_list()).map_err(Refusal::from),
            "eval.run" if exact_memory_wire::binding_in(&f.body).is_some() => Err(exact_memory_wire::not_served(
                op,
                "an evaluation reads no index in this cut; the mode runs in generate and session.generate",
            )),
            "eval.run" => self.start_eval(peer, path, &f, fd),
            "generate" | "session.generate" => self.start_generate(peer, &f, fd),
            #[cfg(feature = "qwen35")]
            _ if session::OPS.contains(&op) => self.handle_session(peer, path, &f, fd),
            _ => Err(Refusal::code("unknown_op")),
        }
    }

    #[cfg(not(any(feature = "keepsake", feature = "qwen35")))]
    fn start_eval(
        self: &Arc<Self>,
        _peer: &Arc<Peer>,
        _path: &Path,
        f: &Frame,
        _fd: Option<File>,
    ) -> std::result::Result<(), Refusal> {
        let _ = self.resolve_model(&f.body)?;
        Err(Refusal::code("unsupported_encoding"))
    }

    #[cfg(any(feature = "keepsake", feature = "qwen35"))]
    fn start_eval(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        path: &Path,
        f: &Frame,
        fd: Option<File>,
    ) -> std::result::Result<(), Refusal> {
        let id = f.request_id;
        let slot = self.resolve_model(&f.body)?;
        let guard = ActiveGuard::enter(slot)?;
        let logits_spec = eval::parse_logits_spec(&f.body).map_err(Refusal::from)?;
        let eval_bytes = read_input(&f.body, fd, EVAL_JSON, usize::MAX)?;
        let work = Work::read(&f.body).map_err(Refusal::from)?;
        let prepared = match &guard.slot().engine {
            #[cfg(feature = "keepsake")]
            LoadedEngine::Keepsake(ks) => {
                eval::prepare_eval(ks, &guard.slot().budget, TEXT_JSON, &eval_bytes, logits_spec)
                    .map_err(Refusal::from)?
            }
            #[cfg(feature = "qwen35")]
            LoadedEngine::Qwen35 { device, prompt, .. } => eval::prepare_eval(
                &(device, prompt),
                &guard.slot().budget,
                CHAT_JSON,
                &eval_bytes,
                logits_spec,
            )
            .map_err(Refusal::from)?,
        };

        let mut ticket = self.scheduler.accept(work).map_err(Refusal::from)?;
        peer.register_call(id).map_err(Refusal::from)?;
        if let Err(e) = peer.event(
            "accepted",
            id,
            json!({"epoch": self.epoch, "scheduling": ticket.work.receipt()}),
        ) {
            peer.remove_call(id);
            return Err(Refusal::from(e));
        }

        let server = Arc::clone(self);
        let peer = Arc::clone(peer);
        let sock_path = path.to_path_buf();
        let queued = Instant::now();
        thread::spawn(move || {
            let guard = guard;
            ticket.admit();
            let queue_us = queued.elapsed().as_micros();
            if peer.cancelled(id) || guard.cancelled() {
                peer.mark_cancelled(id);
                drop(guard);
                peer.finish(id, Value::Null);
                return;
            }
            if peer
                .event(
                    "admitted",
                    id,
                    json!({"queue_wait_us": queue_us, "round": ticket.id, "stats": server.stats()}),
                )
                .is_err()
            {
                drop(guard);
                peer.finish(id, Value::Null);
                return;
            }
            let cancelled = || peer.cancelled(id) || guard.cancelled();
            let slot = guard.slot();
            let exec_res = match &slot.engine {
                #[cfg(feature = "keepsake")]
                LoadedEngine::Keepsake(ks) => eval::execute_eval(
                    ks,
                    &slot.budget,
                    id,
                    &slot.handle,
                    &slot.worker,
                    prepared,
                    &cancelled,
                ),
                #[cfg(feature = "qwen35")]
                LoadedEngine::Qwen35 { device, prompt, .. } => {
                    let _prefill = slot.prefill.lock().unwrap();
                    eval::execute_eval(
                        &(device, prompt),
                        &slot.budget,
                        id,
                        &slot.handle,
                        &slot.worker,
                        prepared,
                        &cancelled,
                    )
                }
            };
            let was_cancelled = peer.cancelled(id) || guard.cancelled();
            drop(guard);
            if was_cancelled {
                peer.mark_cancelled(id);
                peer.finish(id, Value::Null);
                return;
            }
            match exec_res {
                Ok(mut out) => {
                    out.body["stats"] = server.stats();
                    out.body["scheduling"] = ticket.work.receipt();
                    let file = match out.full_logits {
                        Some(ref bytes) => {
                            let dir = match private_dir(&sock_path) {
                                Ok(d) => d,
                                Err(e) => {
                                    peer.finish(
                                        id,
                                        json!({"outcome":"error","error":{"type":"server_error","message":e},"stats":server.stats()}),
                                    );
                                    return;
                                }
                            };
                            match transport::region(dir, bytes) {
                                Ok(f) => Some(f),
                                Err(e) => {
                                    peer.finish(
                                        id,
                                        json!({"outcome":"error","error":{"type":"server_error","message":e},"stats":server.stats()}),
                                    );
                                    return;
                                }
                            }
                        }
                        None => None,
                    };
                    peer.finish_with_fd(id, out.body, file.as_ref());
                }
                Err(e) => {
                    peer.finish(
                        id,
                        json!({
                            "outcome": "error",
                            "error": {"type": "invalid_request_error", "message": e},
                            "stats": server.stats(),
                            "scheduling": ticket.work.receipt(),
                        }),
                    );
                }
            }
        });
        Ok(())
    }

    #[cfg(not(any(feature = "keepsake", feature = "qwen35")))]
    fn start_generate(
        self: &Arc<Self>,
        _peer: &Arc<Peer>,
        f: &Frame,
        _fd: Option<File>,
    ) -> std::result::Result<(), Refusal> {
        let _ = self.resolve_model(&f.body)?;
        Err(Refusal::code("unsupported_encoding"))
    }

    #[cfg(any(feature = "keepsake", feature = "qwen35"))]
    fn start_generate(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        f: &Frame,
        fd: Option<File>,
    ) -> std::result::Result<(), Refusal> {
        let slot = self.resolve_model(&f.body)?;
        let guard = ActiveGuard::enter(slot)?;
        match &guard.slot().engine {
            #[cfg(feature = "keepsake")]
            LoadedEngine::Keepsake(_) => {
                if f.op != "generate" {
                    return Err(Refusal::code("unknown_op"));
                }
                self.start_keepsake_generate(peer, f, fd, guard)
            }
            #[cfg(feature = "qwen35")]
            LoadedEngine::Qwen35 { .. } => self.start_qwen_generate(peer, f, fd, guard),
        }
    }

    #[cfg(feature = "keepsake")]
    fn start_keepsake_generate(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        f: &Frame,
        fd: Option<File>,
        guard: ActiveGuard,
    ) -> std::result::Result<(), Refusal> {
        let start = Instant::now();
        let id = f.request_id;
        let slot = guard.slot();
        #[allow(irrefutable_let_patterns)]
        let LoadedEngine::Keepsake(ks) = &slot.engine else {
            unreachable!()
        };
        let bytes = read_input(&f.body, fd, TEXT_JSON, slot.region_limit(12))?;
        let stream = flag(f.body.get("stream"))?;
        if f.body.get("n").is_some() {
            return Err(Refusal::code("invalid_request"));
        }
        let work = Work::read(&f.body).map_err(Refusal::from)?;
        let request = ks
            .prepare_for(&bytes, f.body.get("params"), &slot.budget, Some(&slot.handle))
            .map_err(Refusal::from)?;
        // The round's read starts before the call is accepted, so that a vault without an active generation
        // is refused before any token (answer 20 F).
        let mut memory = match exact_memory_wire::binding_in(&f.body) {
            None => None,
            Some(value) => {
                let binding = exact_memory_wire::parse_binding(value)?;
                let vocab = slot.memory_vocab()?;
                Some(exact_memory_wire::begin_sessionless(&self.index, binding, vocab)?)
            }
        };
        let mut ticket = self.scheduler.accept(work).map_err(Refusal::from)?;
        peer.register_call(id).map_err(Refusal::from)?;
        let server = Arc::clone(self);
        let peer = Arc::clone(peer);
        thread::spawn(move || {
            let guard = guard;
            ticket.admit();
            let queue_us = start.elapsed().as_micros();
            let slot = guard.slot();
            #[allow(irrefutable_let_patterns)]
            let LoadedEngine::Keepsake(ks) = &slot.engine else {
                unreachable!()
            };
            let round_cancel = memory.as_ref().map(MemoryRound::cancel_signal);
            let cancelled = || {
                peer.cancelled(id) || guard.cancelled() || round_cancel.as_ref().is_some_and(RoundCancel::is_set)
            };
            let mut mixer = memory.as_mut().map(|round| round.mixer(ks.text_encoder()));
            let res = ks.complete_with(request, start, cancelled, mixer.as_mut().map(|m| m as &mut dyn TokenMix));
            drop(mixer);
            let worker_obj = slot.worker.clone();
            let handle = slot.handle.clone();
            let was_cancelled = peer.cancelled(id) || guard.cancelled();
            drop(guard);
            if was_cancelled {
                peer.mark_cancelled(id);
                peer.finish(id, Value::Null);
                return;
            }
            // The round's read ends after its reply, so that a detach that waits for it answers after it.
            let memory = memory;
            match res {
                Ok(run) => {
                    let publish = (|| -> Result<()> {
                        peer.event(
                            "accepted",
                            id,
                            json!({"epoch": server.epoch, "scheduling": ticket.work.receipt()}),
                        )?;
                        peer.event(
                            "admitted",
                            id,
                            json!({"queue_wait_us": queue_us, "round": ticket.id, "stats": server.stats()}),
                        )?;
                        peer.event(
                            "first_token",
                            id,
                            json!({"phase": "content", "ttft_us": run.first_us}),
                        )?;
                        if stream {
                            for piece in &run.pieces {
                                if !piece.is_empty() {
                                    peer.event(
                                        "token",
                                        id,
                                        json!({"phase": "content", "text": piece}),
                                    )?;
                                }
                            }
                        }
                        let n = run.ids.len();
                        let p = run.prompt.len();
                        let mut body = json!({
                            "outcome": "done",
                            "model": handle,
                            "message": {"role": "assistant", "content": run.pieces.concat()},
                            "finish_reason": run.end,
                            "usage": {
                                "prompt_tokens": p,
                                "completion_tokens": n,
                                "total_tokens": p + n,
                                "inference_calls": [{
                                    "worker": worker_obj,
                                    "output_tokens": n,
                                    "end_reason": run.end,
                                    "ttft_us": run.first_us,
                                }],
                            },
                            "timings": {
                                "prompt_n": p,
                                "predicted_n": n,
                                "admission_wait_ms": queue_us as f64 / 1000.0,
                            },
                            "stats": server.stats(),
                            "scheduling": ticket.work.receipt(),
                        });
                        if run.exact {
                            body["token_ids"] = json!(run.ids);
                            body["prompt_ids_sha256"] = json!(crate::ids_sha256(&run.prompt));
                        }
                        if let Some(memory) = &memory {
                            body[BINDING] = memory.turn_record();
                        }
                        peer.finish(id, body);
                        Ok(())
                    })();
                    if publish.is_err() {
                        peer.finish(id, Value::Null);
                    }
                }
                Err(_) => match memory.as_ref().and_then(MemoryRound::stopped) {
                    Some(refusal) => peer.refuse_call(id, &refusal),
                    None => peer.refuse_or_cancel(id, "invalid_input"),
                },
            }
            drop(memory);
        });
        Ok(())
    }

    #[cfg(feature = "qwen35")]
    fn start_qwen_generate(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        f: &Frame,
        fd: Option<File>,
        guard: ActiveGuard,
    ) -> std::result::Result<(), Refusal> {
        let id = f.request_id;
        let slot = guard.slot();
        if f.body["input"]["encoding"] == TEXT_JSON {
            return Err(Refusal::code("unsupported_encoding"));
        }
        #[allow(irrefutable_let_patterns)]
        let LoadedEngine::Qwen35 {
            device, sessions, ..
        } = &slot.engine
        else {
            unreachable!()
        };
        let params = f.body.get("params").cloned().unwrap_or_else(|| json!({}));
        let model_ok = params["model"].is_null()
            || params["model"] == device.model_id()
            || params["model"] == slot.handle.as_str()
            || params["model"] == slot.model_digest.as_str();
        if !params.is_object()
            || [
                "messages",
                "tools",
                "work_class",
                "priority",
                "deadline",
                "admission",
            ]
            .iter()
            .any(|k| params.get(*k).is_some())
            || (!params["temperature"].is_null() && params["temperature"].as_f64() != Some(0.0))
            || !model_ok
        {
            return Err(Refusal::code("invalid_request"));
        }
        let max = match params.get("max_tokens") {
            None => 1usize,
            Some(n) => n
                .as_u64()
                .and_then(|x| usize::try_from(x).ok())
                .filter(|&x| x > 0)
                .ok_or_else(|| Refusal::code("invalid_request"))?,
        };
        let stream = flag(f.body.get("stream"))?;
        let exact = flag(params.get("return_token_ids"))?;
        let work = Work::read(&f.body).map_err(Refusal::from)?;
        let per_token = device.state_bytes_per_token().saturating_add(8);
        let conversation = parse_chat(&read_input(
            &f.body,
            fd,
            CHAT_JSON,
            slot.region_limit(per_token),
        )?)?;
        let mut memory = self.qwen_memory_round(slot, sessions, f)?;
        let accepted = Instant::now();
        let mut ticket = self.scheduler.accept(work).map_err(Refusal::from)?;
        let branch = {
            peer.register_call(id).map_err(Refusal::from)?;
            if f.op == "session.generate" {
                let claimed = sessions.lock().unwrap().claim(&f.body["session"]);
                match claimed {
                    Ok(b) => {
                        if let Some(memory) = &memory {
                            sessions
                                .lock()
                                .unwrap()
                                .set_binding_params(&f.body["session"], memory.params().clone());
                        }
                        Some(b)
                    }
                    Err(e) => {
                        peer.remove_call(id);
                        return Err(Refusal::from(e));
                    }
                }
            } else {
                None
            }
        };
        if let Err(e) = peer.event(
            "accepted",
            id,
            json!({"epoch": self.epoch, "scheduling": ticket.work.receipt()}),
        ) {
            peer.remove_call(id);
            return Err(Refusal::from(e));
        }

        let server = Arc::clone(self);
        let peer = Arc::clone(peer);
        thread::spawn(move || {
            let guard = guard;
            let result = server.run_qwen_generate(
                &peer,
                &guard,
                &mut ticket,
                id,
                accepted,
                conversation,
                params,
                stream,
                exact,
                max,
                branch.as_ref(),
                memory.as_mut(),
            );
            let mut body = match (result, &memory) {
                (Ok(mut body), Some(memory)) => {
                    body[BINDING] = memory.turn_record();
                    body
                }
                (Ok(body), None) => body,
                (Err(e), memory) => match memory.as_ref().and_then(|m| Some((m, m.stopped()?))) {
                    Some((memory, refusal)) => memory.failed_body(&refusal),
                    None => json!({"outcome":"error","error":{"type":"invalid_request_error","message":e}}),
                },
            };
            if branch.as_ref().is_some_and(Branch::cancelled) || guard.cancelled() {
                peer.mark_cancelled(id);
            }
            drop(branch);
            drop(guard);
            body["stats"] = server.stats();
            body["scheduling"] = ticket.work.receipt();
            peer.finish(id, body);
            // The round's read ends after its reply, so that a detach that waits for it answers after it.
            drop(memory);
        });
        Ok(())
    }

    /// The exact memory's round of a Qwen3.5 request, started before the call is accepted (answer 20 F):
    /// a sessionless `generate` carries its whole binding; a `session.generate` of a bound session reads its
    /// session's binding with the update the request carries. A request without a binding, of a session
    /// without one, runs as before. An error in the session's own fields is left to the claim, as before.
    #[cfg(feature = "qwen35")]
    fn qwen_memory_round(
        &self,
        slot: &ModelSlot,
        sessions: &Mutex<Sessions<QwenCache>>,
        f: &Frame,
    ) -> std::result::Result<Option<MemoryRound>, Refusal> {
        let update = exact_memory_wire::binding_in(&f.body);
        if f.op != "session.generate" {
            let Some(value) = update else { return Ok(None) };
            let binding = exact_memory_wire::parse_binding(value)?;
            let vocab = slot.memory_vocab()?;
            return exact_memory_wire::begin_sessionless(&self.index, binding, vocab).map(Some);
        }
        let bound = match sessions.lock().unwrap().binding_of(&f.body["session"]) {
            Ok(Some(_)) => true,
            Ok(None) if update.is_some() => return Err(exact_memory_wire::unbound_session()),
            _ => false,
        };
        if !bound {
            return Ok(None);
        }
        let vocab = slot.memory_vocab()?;
        let sessions = sessions.lock().unwrap();
        let Ok(Some(binding)) = sessions.binding_of(&f.body["session"]) else { return Ok(None) };
        let params = binding.round_params(update)?;
        binding
            .begin_round(&self.index, params, vocab)
            .map(Some)
            .map_err(|refusal| exact_memory_wire::for_session(refusal, &f.body["session"]["handle"]))
    }

    #[cfg(feature = "qwen35")]
    #[allow(clippy::too_many_arguments)]
    fn run_qwen_generate(
        &self,
        peer: &Peer,
        guard: &ActiveGuard,
        ticket: &mut Ticket,
        id: u64,
        accepted: Instant,
        conversation: Value,
        params: Value,
        stream: bool,
        exact: bool,
        max: usize,
        branch: Option<&Branch<QwenCache>>,
        mut memory: Option<&mut MemoryRound>,
    ) -> Result<Value> {
        let slot = guard.slot();
        #[allow(irrefutable_let_patterns)]
        let LoadedEngine::Qwen35 { device, prompt, .. } = &slot.engine else {
            unreachable!()
        };
        let queued = Instant::now();
        ticket.admit();
        let admission = queued.elapsed();
        if peer.cancelled(id) || guard.cancelled() || branch.is_some_and(Branch::cancelled) {
            return Err("cancelled".into());
        }
        let (_, prompt_ids) = prompt.prepare(&conversation, &params, true)?;
        if prompt_ids.is_empty() {
            return Err("empty prompt".into());
        }
        let _pages = slot
            .budget
            .reserve(prompt_ids.len().checked_add(max).ok_or("context overflow")?)
            .map_err(|_| "cache page budget exceeded")?;
        let (mut cache, prefix) = match branch {
            Some(b) => b.attach(&prompt_ids),
            None => (QwenCache::default(), 0),
        };
        peer.event(
            "admitted",
            id,
            json!({"queue_wait_us": admission.as_micros(), "round": ticket.id, "stats": self.stats()}),
        )?;
        let mut first = None;
        let enqueued = Instant::now();
        let prefill = slot.prefill.lock().unwrap();
        let engine_wait = enqueued.elapsed();
        device.ingest(&mut cache, &prompt_ids[prefix..])?;
        drop(prefill);
        // The cursor is built again at each round from the round's prompt ids (a table read per id; the
        // text is never encoded again), then grows by one entry a pick.
        let round_cancel = memory.as_deref().map(MemoryRound::cancel_signal);
        let mut mixer = memory.as_deref_mut().map(|round| round.mixer(prompt));
        if let Some(mixer) = mixer.as_mut() {
            prompt_ids.iter().try_for_each(|&id| mixer.commit(id))?;
        }
        let mut decoder = prompt.stream_decoder(true);
        let mut emit = |text: String| -> Result<()> {
            if text.is_empty() {
                return Ok(());
            }
            if stream {
                peer.event("token", id, json!({"phase": "content", "text": text}))?;
            }
            Ok(())
        };
        let mix = mixer.as_mut().map(|m| m as &mut dyn TokenMix);
        let run = complete_mixed(device, cache, max, mix, |token| {
            if peer.cancelled(id)
                || guard.cancelled()
                || branch.is_some_and(Branch::cancelled)
                || round_cancel.as_ref().is_some_and(RoundCancel::is_set)
            {
                return Err("cancelled".into());
            }
            let text = decoder.push(token)?;
            if first.is_none() {
                let us = accepted.elapsed().as_micros();
                first = Some(us);
                peer.event("first_token", id, json!({"phase": "content", "ttft_us": us}))?;
            }
            emit(text)
        })?;
        emit(decoder.finish()?)?;
        let final_content = prompt.decode(&run.ids(), true)?;
        let n = run.trace.picks.len();
        let timings = json!({
            "prompt_n": prompt_ids.len(),
            "predicted_n": n,
            "admission_wait_ms": admission.as_secs_f64() * 1000.0,
            "enqueue_wait_ms": engine_wait.as_secs_f64() * 1000.0,
        });
        let stopped = run.trace.picks.last().is_some_and(|p| device.is_stop(p.id));
        let reason = if stopped { "stop" } else { "length" };
        let mut receipt = json!({"worker": slot.worker, "output_tokens": n, "end_reason": reason});
        if let Some(us) = first.filter(|us| *us > 0) {
            receipt["ttft_us"] = json!(us);
        }
        let usage = json!({
            "prompt_tokens": prompt_ids.len(),
            "completion_tokens": n,
            "total_tokens": prompt_ids.len() + n,
            "inference_calls": [receipt],
        });
        let mut result = json!({
            "outcome": "done",
            "model": slot.handle,
            "message": {"role": "assistant", "content": final_content},
            "finish_reason": reason,
            "usage": usage,
            "timings": timings,
        });
        if exact {
            result["token_ids"] = json!(run.ids());
            result["top_two_gaps"] =
                json!(run.trace.picks.iter().map(|p| p.margin).collect::<Vec<_>>());
            result["prompt_ids_sha256"] = json!(ids_sha256(&prompt_ids));
        }
        Ok(result)
    }

    #[cfg(feature = "qwen35")]
    fn handle_session(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        path: &Path,
        f: &Frame,
        fd: Option<File>,
    ) -> std::result::Result<(), Refusal> {
        let op = f.op.as_str();
        let id = f.request_id;
        let slot = self.resolve_model(&f.body)?;
        let guard = ActiveGuard::enter(slot)?;
        let slot_ref = guard.slot();
        #[allow(irrefutable_let_patterns)]
        let LoadedEngine::Qwen35 {
            device,
            prompt,
            sessions,
        } = &slot_ref.engine
        else {
            return Err(Refusal::code("unknown_op"));
        };
        let mut ticket =
            if matches!(op, "session.export" | "session.import" | "session.suffix_commit") {
                Some(
                    self.scheduler
                        .accept(Work::read(&f.body).map_err(Refusal::from)?)
                        .map_err(Refusal::from)?,
                )
            } else {
                None
            };
        if let Some(t) = ticket.as_mut() {
            t.admit();
        }
        if op == "session.create" {
            if let Some(value) = exact_memory_wire::binding_in(&f.body) {
                // The binding is checked and opened before the session exists: the mode, its params, the
                // model's table, the generation and N2 (answer 29).
                let request = exact_memory_wire::parse_binding(value)?;
                slot_ref.memory_vocab()?;
                let binding = SessionBinding::open(&self.index, request)?;
                let mut reply = sessions
                    .lock()
                    .unwrap()
                    .create_bound(&f.body, binding)
                    .map_err(Refusal::from)?;
                drop(guard);
                reply.body["stats"] = self.stats();
                return peer.write(Frame::new(op, id, reply.body), None).map_err(Refusal::from);
            }
        }
        // `session.import` takes the host's grant again (a snapshot carries no binding): checked and opened
        // as at `session.create`, and against the binding the session already holds. A fork of a pinned
        // session pins the same generation for its branch. Both before the op changes the session.
        let imported = match (op, exact_memory_wire::binding_in(&f.body)) {
            ("session.import", Some(value)) => {
                let request = exact_memory_wire::parse_binding(value)?;
                slot_ref.memory_vocab()?;
                if let Ok(Some(held)) = sessions.lock().unwrap().binding_of(&f.body) {
                    held.check_grant(&request)?;
                }
                Some(
                    SessionBinding::open(&self.index, request)
                        .map_err(|refusal| exact_memory_wire::for_session(refusal, &f.body["handle"]))?,
                )
            }
            _ => None,
        };
        let fork_pin = match op {
            "session.fork" => match sessions.lock().unwrap().binding_of(&f.body) {
                Ok(Some(held)) => held.pin_for_fork(&self.index)?,
                _ => None,
            },
            _ => None,
        };
        let limit = slot_ref.region_limit(device.state_bytes_per_token().saturating_add(8));
        let mut conversation = Value::Null;
        let mut snapshot = Vec::new();
        match op {
            "session.append" | "session.fork" => {
                conversation = parse_chat(&read_input(&f.body, fd, CHAT_JSON, limit)?)?;
            }
            "session.import" => snapshot = read_input(&f.body, fd, SNAPSHOT_V1, limit)?,
            _ => (),
        }
        let mut reply = sessions
            .lock()
            .unwrap()
            .op(device, prompt, op, &f.body, &conversation, &snapshot)
            .map_err(Refusal::from)?;
        if matches!(op, "session.fork" | "session.import") {
            let mut sessions = sessions.lock().unwrap();
            if let Some(binding) = imported {
                match sessions.binding_mut(&f.body) {
                    Some(held) => held.set_params(binding.params().clone()),
                    None => sessions.bind(&f.body, binding),
                }
            }
            if let Some(held) = sessions.binding_mut(&f.body) {
                if op == "session.fork" {
                    held.set_branch_pin(fork_pin);
                }
                reply.body[BINDING] = held.echo();
            }
        }
        reply.wait_for_release();
        let file = if let Some(bytes) = reply.bytes {
            reply.body["output"]["buffer_id"] = json!(id);
            Some(
                transport::region(private_dir(path).map_err(Refusal::from)?, &bytes)
                    .map_err(|_| Refusal::code("snapshot_busy"))?,
            )
        } else {
            None
        };
        drop(guard);
        reply.body["stats"] = self.stats();
        peer.write(Frame::new(op, id, reply.body), file.as_ref())
            .map_err(Refusal::from)
    }
}

#[cfg(all(test, feature = "qwen35"))]
mod tests {
    //! `model.load` itself, with the Metal attempt failed by the test hook:
    //! the fallback and the refusal run on targets without Metal.
    use super::*;
    use crate::execution::{CUDA_UNSUPPORTED, METAL_NOT_COMPILED};
    use crate::execution::test_hook::InjectedMetalFailure;
    use crate::qwen35::{test_support::model_file, tiny};

    const PIPELINE: &str = "pipeline q35_fa_tile needs 256 threads a threadgroup, the device allows 128";
    const PARITY: &str = "startup parity check failed: max scaled diff 0.31 exceeds the bound 0.02";

    fn server() -> DeviceServer {
        DeviceServer::new(&serde_json::from_value(json!({"mode": "device"})).unwrap()).unwrap()
    }

    fn without_epoch(identity: &Value) -> Value {
        let mut identity = identity.clone();
        identity.as_object_mut().unwrap().remove("backend_epoch");
        identity
    }

    #[test]
    fn auto_with_a_failed_metal_device_runs_the_exact_cpu_path_and_names_the_reason() {
        let data = tiny::tiny();
        let server = server();
        let plain = server
            .model_load(&json!({"input_encoding": "chat_json", "backend": "cpu", "observe_only": true}),
                        Some(model_file(&data)))
            .unwrap();
        assert_eq!(plain["execution"]["fallback_reason"], Value::Null);
        for (index, reason) in [PIPELINE, PARITY].into_iter().enumerate() {
            let _hook = InjectedMetalFailure::new(reason);
            let observed = server
                .model_load(&json!({"input_encoding": "chat_json", "backend": "auto", "observe_only": true}),
                            Some(model_file(&data)))
                .unwrap();
            let execution = &observed["execution"];
            assert_eq!(execution["backend"], "cpu");
            assert_eq!(execution["fallback_reason"], reason);
            assert_eq!(execution["cpu_packed"], true);
            assert_eq!(execution["packed_bytes"], execution["packed_bytes_needed"]);
            assert_eq!(observed["identity"], plain["identity"]);
            assert!(observed["identity"].get("backend_epoch").is_none());

            let handle = format!("q-{index}");
            let live = server
                .model_load(&json!({"handle": handle, "input_encoding": "chat_json", "backend": "auto",
                                    "pins": plain["identity"]}),
                            Some(model_file(&data)))
                .unwrap();
            assert_eq!(&live["execution"], execution);
            assert_eq!(live["identity"]["backend"], "cpu");
            assert!(live["identity"]["backend_epoch"].is_string());
            assert_eq!(without_epoch(&live["identity"]), plain["identity"]);
            assert_eq!(live["worker"]["identity"], live["identity"]);
            let list = server.model_list();
            let entry = list["models"].as_array().unwrap().iter()
                .find(|m| m["handle"] == handle.as_str()).unwrap();
            assert_eq!(&entry["execution"], execution);
            assert_eq!(entry["identity"], live["identity"]);
            println!("auto after an injected failure: {execution}");
        }
        assert_eq!(server.model_list()["models"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn metal_with_a_failed_device_refuses_with_the_reason_and_registers_nothing() {
        let data = tiny::tiny();
        let server = server();
        let _hook = InjectedMetalFailure::new(PARITY);
        let pins = server
            .model_load(&json!({"input_encoding": "chat_json", "backend": "cpu", "observe_only": true}),
                        Some(model_file(&data)))
            .unwrap()["identity"].clone();
        for observe_only in [false, true] {
            let refusal = server
                .model_load(&json!({"handle": "q", "input_encoding": "chat_json", "backend": "metal",
                                    "pins": pins, "observe_only": observe_only}),
                            Some(model_file(&data)))
                .err()
                .unwrap();
            assert_eq!(refusal.body, json!({"code": "unsupported_backend", "message": "unsupported_backend",
                                            "detail": PARITY}));
            println!("metal after an injected failure: {}", refusal.body);
        }
        assert_eq!(server.model_list()["models"], json!([]));
        let stats = server.stats();
        assert_eq!((stats["loaded_models"].clone(), stats["gpu_bytes"].clone()), (json!(0), json!(0)));
    }

    #[test]
    fn backend_refusals_without_the_hook() {
        let data = tiny::tiny();
        let server = server();
        // `cuda` is refused before the descriptor is looked at.
        let cuda = server.model_load(&json!({"backend": "cuda", "pins": {}}), None).err().unwrap();
        assert_eq!(cuda.body, json!({"code": "unsupported_backend", "message": "unsupported_backend",
                                     "detail": CUDA_UNSUPPORTED}));
        let bogus = server.model_load(&json!({"backend": "gpu"}), None).err().unwrap();
        assert_eq!(bogus.body, json!({"code": "invalid_request", "message": "invalid_request"}));
        #[cfg(not(target_os = "macos"))]
        {
            // `metal` without Metal: the same answer with a valid file, an
            // unusable one and none at all, as it is given before the file is read.
            let not_compiled = json!({"code": "unsupported_backend", "message": "unsupported_backend",
                                      "detail": METAL_NOT_COMPILED});
            for (observe_only, fd) in [(true, Some(model_file(&data))), (false, Some(model_file(&data))),
                                       (true, Some(model_file(&data[..data.len() / 2]))),
                                       (false, Some(model_file(&data[..100]))), (true, None), (false, None)] {
                let refusal = server
                    .model_load(&json!({"input_encoding": "chat_json", "backend": "metal",
                                        "observe_only": observe_only, "pins": {}}), fd)
                    .err()
                    .unwrap();
                assert_eq!(refusal.body, not_compiled);
            }
            // Without an encoding either: the refusal does not wait for the file to be sniffed.
            let bare = server.model_load(&json!({"backend": "metal"}), None).err().unwrap();
            assert_eq!(bare.body, not_compiled);
            assert_eq!(server.model_list()["models"], json!([]));
            let auto = server
                .model_load(&json!({"input_encoding": "chat_json", "backend": "auto", "observe_only": true}),
                            Some(model_file(&data)))
                .unwrap();
            assert_eq!(auto["execution"]["backend"], "cpu");
            assert_eq!(auto["execution"]["fallback_reason"], Value::Null);
        }
        let _ = (&data, METAL_NOT_COMPILED);
    }
}
