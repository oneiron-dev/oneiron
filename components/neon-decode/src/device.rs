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

pub use crate::activity::ActiveTracker;
use crate::{
    backend::{self, Budget},
    exact_memory_wire,
    execution::{refuse_before_load, BackendRefusal, RequestedBackend},
    frame::{self, Frame, CHAT_JSON, EVAL_JSON, TEXT_JSON},
    identity,
    index_wire::{self, IndexRegistry, IndexSettings},
    nonce,
    prompt::Config,
    server::{flag, Mode, Peer},
    transport, Result,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs::File,
    path::Path,
    sync::{Arc, Mutex},
    thread,
};

#[cfg(any(feature = "keepsake", feature = "qwen35"))]
use crate::{
    backend::PAGE,
    eval,
    exact_memory::{ModeError, Vocab},
    exact_memory_wire::MemoryRound,
    schedule::Work,
    server::input,
};
#[cfg(any(feature = "keepsake", feature = "qwen35"))]
use std::{sync::OnceLock, time::Instant};

#[cfg(feature = "keepsake")]
use crate::server::TextRequest;
#[cfg(feature = "qwen35")]
use crate::{
    backend::DecodeBackend,
    exact_memory_wire::{SessionBinding, BINDING},
    frame::SNAPSHOT_V1,
    prompt::Prompt,
    qwen35::{Cache as QwenCache, LoadError, Qwen35},
    server::{session_input, ChatModel, ChatRequest},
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
        Self { body: json!({"code": code, "message": code}) }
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
        Self::code(&code)
    }
}

impl From<&str> for Refusal {
    fn from(code: &str) -> Self {
        Self::code(code)
    }
}

#[cfg(any(feature = "keepsake", feature = "qwen35"))]
pub struct ActiveGuard {
    slot: Arc<ModelSlot>,
    activity: crate::activity::Activity,
}

#[cfg(any(feature = "keepsake", feature = "qwen35"))]
impl ActiveGuard {
    fn enter(slot: Arc<ModelSlot>) -> std::result::Result<Self, Refusal> {
        let activity = slot.active.enter().ok_or("model_unloading")?;
        Ok(Self { slot, activity })
    }
}

pub enum LoadedEngine {
    #[cfg(feature = "keepsake")]
    Keepsake(crate::keepsake::Keepsake),
    #[cfg(feature = "qwen35")]
    Qwen35 { device: Qwen35, prompt: Prompt, sessions: Mutex<Sessions<QwenCache>> },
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
            Some(pages) => pages.saturating_mul(PAGE).saturating_mul(per_token).saturating_add(1 << 20),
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
}

#[cfg(all(feature = "keepsake", feature = "qwen35"))]
fn sniff_gguf_encoding(file: &File) -> &'static str {
    use std::os::unix::fs::FileExt;
    let mut buf = vec![0u8; 65536];
    let n = file.read_at(&mut buf, 0).unwrap_or(0);
    let head = &buf[..n];
    if head.windows(6).any(|w| w == b"qwen35") {
        CHAT_JSON
    } else {
        TEXT_JSON
    }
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
            registry: Mutex::new(Registry { models: BTreeMap::new(), used_bytes: 0, reserved_pages: 0 }),
            index: IndexRegistry::new(index),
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
        vec![
            #[cfg(feature = "keepsake")]
            TEXT_JSON,
            #[cfg(feature = "qwen35")]
            CHAT_JSON,
        ]
    }

    fn models_and_stats(&self) -> (Vec<Value>, Value) {
        let reg = self.registry.lock().unwrap();
        let models = reg.models.values().map(|s| s.list_entry()).collect();
        (models, self.stats_locked(&reg))
    }

    fn hello(&self) -> Value {
        let (models, stats) = self.models_and_stats();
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
        let epoch = self.epoch.clone();
        let server = Arc::new(self);
        Mode::Device.serve(socket, epoch, move |peer, f, mut files| {
            if index_wire::is_index_op(&f.op) {
                server.dispatch_index(peer, f, files)
            } else {
                server.dispatch(peer, f, files.pop())
            }
        })
    }

    fn resolve_model(&self, body: &Value) -> std::result::Result<Arc<ModelSlot>, Refusal> {
        let reg = self.registry.lock().unwrap();
        let explicit = match body.get("model") {
            None | Some(Value::Null) => None,
            Some(v) => {
                Some(v.as_str().filter(|s| !s.is_empty()).ok_or_else(|| Refusal::code("invalid_request"))?)
            }
        };
        match explicit {
            Some(name) => {
                if let Some(slot) = reg.models.get(name) {
                    return Ok(Arc::clone(slot));
                }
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
    fn insufficient_memory(&self, reg: &Registry, asked: u64, asked_pages: Option<usize>) -> Refusal {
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
        let (models, stats) = self.models_and_stats();
        json!({"models": models, "stats": stats})
    }

    // Check the file's lower bound before loading, then the measured footprint
    // under the publication lock. Other loads may have consumed capacity meanwhile.
    #[cfg(any(feature = "keepsake", feature = "qwen35"))]
    fn check_capacity(
        &self,
        reg: &Registry,
        handle: Option<&str>,
        bytes: u64,
        pages: Option<usize>,
        cap: Option<u64>,
    ) -> std::result::Result<(), Refusal> {
        if handle.is_some_and(|name| reg.models.contains_key(name)) {
            return Err(Refusal::code("handle_exists"));
        }
        let over_pages = pages
            .zip(self.device_budget.limit())
            .is_some_and(|(asked, limit)| reg.reserved_pages.saturating_add(asked) > limit);
        let free = self.gpu_budget_bytes.saturating_sub(reg.used_bytes);
        if over_pages || bytes > free || cap.is_some_and(|limit| bytes > limit) {
            return Err(self.insufficient_memory(reg, bytes, pages));
        }
        Ok(())
    }

    fn model_load(&self, body: &Value, fd: Option<File>) -> std::result::Result<Value, Refusal> {
        let obj = body.as_object().ok_or_else(|| Refusal::code("invalid_request"))?;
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
            Some(v) => Some(v.as_u64().ok_or_else(|| Refusal::code("invalid_request"))?),
        };
        let backend = match obj.get("backend") {
            None | Some(Value::Null) => "auto",
            Some(v) => v.as_str().ok_or_else(|| Refusal::code("invalid_request"))?,
        };
        // Unsupported backends must refuse before inspecting the descriptor.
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
        let file_len = transport::check_model_fd(&file).map_err(|_| Refusal::code("invalid_input"))?;

        #[cfg(not(any(feature = "keepsake", feature = "qwen35")))]
        {
            let _ = (observe_only, req_handle, req_pages, req_budget_bytes, req_encoding, pins, file_len);
            Err(Refusal::code("unsupported_encoding"))
        }

        #[cfg(any(feature = "keepsake", feature = "qwen35"))]
        {
            let encoding = match req_encoding {
                Some(e) => e,
                None => {
                    if pins.get("library_version").and_then(Value::as_str) == Some(identity::QWEN35_VERSION)
                        || pins
                            .get("template")
                            .and_then(Value::as_str)
                            .is_some_and(|s| s.starts_with("mini:"))
                    {
                        CHAT_JSON
                    } else if pins.get("library_version").and_then(Value::as_str) == Some("keepsake-f32/1")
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

            if !observe_only {
                let reg = self.registry.lock().unwrap();
                self.check_capacity(&reg, req_handle.as_deref(), file_len, req_pages, req_budget_bytes)?;
            }

            let slot_budget = match req_pages {
                Some(n) => Budget::new(n),
                None => Arc::clone(&self.device_budget),
            };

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
                    let prefer_sha256 =
                        pins.get("model").and_then(Value::as_str).is_some_and(|s| s.starts_with("sha256:"));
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
                        Qwen35::try_load_with_options(file, backend, self.packed_bytes_at_most).map_err(
                            |e| match e {
                                LoadError::Backend(refusal) => backend_refusal(refusal),
                                LoadError::Model(_) => Refusal::code("invalid_input"),
                            },
                        )?;
                    let obs =
                        identity::observed(&dev, &prompt).map_err(|_| Refusal::code("invalid_input"))?;
                    let execution = dev.execution();
                    let bytes = dev.resident_bytes();
                    let compat = session::compatibility(&obs, &dev);
                    let sessions = Mutex::new(Sessions::new(Arc::clone(&slot_budget), compat));
                    (
                        LoadedEngine::Qwen35 { device: dev, prompt, sessions },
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

            if !pins.is_object() {
                return Err(Refusal::with_detail("pin_mismatch", "missing pins object"));
            }
            identity::verify(&pins, &observed)
                .map_err(|detail| Refusal::with_detail("pin_mismatch", &detail))?;

            let model_epoch = nonce()?;
            let mut identity = observed;
            identity["backend_epoch"] = json!(model_epoch);
            let worker = identity::make_worker(&identity);
            let model_digest = identity["model"].as_str().unwrap_or_default().to_owned();
            let handle = req_handle.unwrap_or_else(|| format!("m-{}", &model_epoch[..12]));
            let mut reg = self.registry.lock().unwrap();
            self.check_capacity(&reg, Some(&handle), resident_bytes, req_pages, req_budget_bytes)?;
            let slot = Arc::new(ModelSlot {
                handle: handle.clone(),
                model_digest,
                input_encodings,
                identity,
                execution,
                worker,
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
            let mut reply = json!({
                "handle": handle,
                "model": slot.model_digest,
                "input_encodings": slot.input_encodings,
                "identity": slot.identity,
                "execution": slot.execution,
                "worker": slot.worker,
                "gpu_bytes": resident_bytes,
            });
            reg.models.insert(handle, slot);
            reply["stats"] = self.stats_locked(&reg);
            Ok(reply)
        }
    }

    fn model_unload(&self, body: &Value) -> std::result::Result<Value, Refusal> {
        let obj = body.as_object().ok_or_else(|| Refusal::code("invalid_request"))?;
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
        f: &Frame,
        files: Vec<File>,
    ) -> std::result::Result<(), Refusal> {
        let op = f.op.as_str();
        let id = f.request_id;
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
        f: &Frame,
        fd: Option<File>,
    ) -> std::result::Result<(), Refusal> {
        let op = f.op.as_str();
        let reply = match op {
            "hello" => self.hello(),
            "stats" => self.stats(),
            "model.load" => self.model_load(&f.body, fd)?,
            "model.unload" => self.model_unload(&f.body)?,
            "model.list" => self.model_list(),
            "eval.run" if exact_memory_wire::binding_in(&f.body).is_some() => return Err(exact_memory_wire::not_served(
                op, "an evaluation reads no index in this cut; the mode runs in generate and session.generate",
            )),
            #[cfg(any(feature = "keepsake", feature = "qwen35"))]
            "eval.run" => return self.start_eval(peer, f, fd),
            #[cfg(any(feature = "keepsake", feature = "qwen35"))]
            "generate" | "session.generate" => return self.start_generate(peer, f, fd),
            #[cfg(not(any(feature = "keepsake", feature = "qwen35")))]
            "eval.run" | "generate" | "session.generate" => {
                self.resolve_model(&f.body)?;
                return Err(Refusal::code("unsupported_encoding"));
            }
            #[cfg(feature = "qwen35")]
            _ if session::OPS.contains(&op) => return self.handle_session(peer, f, fd),
            _ => return Err(Refusal::code("unknown_op")),
        };
        peer.reply(op, f.request_id, reply).map_err(Into::into)
    }

    #[cfg(any(feature = "keepsake", feature = "qwen35"))]
    fn start_eval(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        f: &Frame,
        fd: Option<File>,
    ) -> std::result::Result<(), Refusal> {
        let id = f.request_id;
        let slot = self.resolve_model(&f.body)?;
        let guard = ActiveGuard::enter(slot)?;
        let logits_spec = eval::parse_logits_spec(&f.body)?;
        let eval_bytes = input(&f.body, fd, EVAL_JSON, usize::MAX)?;
        let work = Work::read(&f.body)?;
        let prepared = match &guard.slot.engine {
            #[cfg(feature = "keepsake")]
            LoadedEngine::Keepsake(ks) => {
                eval::prepare_eval(ks, &guard.slot.budget, TEXT_JSON, &eval_bytes, logits_spec)?
            }
            #[cfg(feature = "qwen35")]
            LoadedEngine::Qwen35 { device, prompt, .. } => eval::prepare_eval(
                &(device, prompt),
                &guard.slot.budget,
                CHAT_JSON,
                &eval_bytes,
                logits_spec,
            )?,
        };

        let mut call = peer.register(id, work)?;
        call.accepted()?;
        let server = Arc::clone(self);
        let queued = Instant::now();
        thread::spawn(move || {
            let wait = call.admit(queued);
            if guard.activity.cancelled() {
                call.mark_cancelled();
            }
            if call.cancelled() || call.admitted(wait, server.stats()).is_err() {
                drop(guard);
                return call.finish(Value::Null);
            }
            let cancelled = || call.cancelled() || guard.activity.cancelled();
            let slot = &guard.slot;
            let exec_res = match &slot.engine {
                #[cfg(feature = "keepsake")]
                LoadedEngine::Keepsake(ks) => {
                    eval::execute_eval(ks, &slot.budget, id, &slot.handle, &slot.worker, prepared, &cancelled)
                }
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
            if guard.activity.cancelled() {
                call.mark_cancelled();
            }
            drop(guard);
            call.finish_eval(exec_res, || server.stats());
        });
        Ok(())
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
        match &guard.slot.engine {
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
        let slot = &guard.slot;
        #[allow(irrefutable_let_patterns)]
        let LoadedEngine::Keepsake(ks) = &slot.engine
        else {
            unreachable!()
        };
        let (request, work) =
            TextRequest::read(f, fd, ks, &slot.budget, slot.region_limit(12), Some(&slot.handle))?;
        // A missing generation must refuse before the first token.
        let mut memory = self.sessionless_memory(slot, f)?;
        let mut call = peer.register(id, work)?;
        let server = Arc::clone(self);
        thread::spawn(move || {
            let slot = &guard.slot;
            #[allow(irrefutable_let_patterns)]
            let LoadedEngine::Keepsake(ks) = &slot.engine
            else {
                unreachable!()
            };
            let output = request.run(&mut call, start, ks, memory.as_mut(), || guard.activity.cancelled());
            let worker = slot.worker.clone();
            let handle = json!(slot.handle);
            if guard.activity.cancelled() {
                call.mark_cancelled();
            }
            drop(guard);
            if call.cancelled() {
                return call.finish(Value::Null);
            }
            output.publish(call, &worker, &handle, memory.as_ref(), || server.stats());
            // A waiting detach must reply after the round's own terminal.
            drop(memory);
        });
        Ok(())
    }

    #[cfg(any(feature = "keepsake", feature = "qwen35"))]
    fn sessionless_memory(
        &self,
        slot: &ModelSlot,
        f: &Frame,
    ) -> std::result::Result<Option<MemoryRound>, Refusal> {
        let Some(value) = exact_memory_wire::binding_in(&f.body) else { return Ok(None) };
        let binding = exact_memory_wire::parse_binding(value)?;
        let vocab = slot.memory_vocab()?;
        exact_memory_wire::begin_sessionless(&self.index, binding, vocab).map(Some)
    }

    #[cfg(feature = "qwen35")]
    fn start_qwen_generate(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        f: &Frame,
        fd: Option<File>,
        guard: ActiveGuard,
    ) -> std::result::Result<(), Refusal> {
        let slot = &guard.slot;
        #[allow(irrefutable_let_patterns)]
        let LoadedEngine::Qwen35 { device, sessions, .. } = &slot.engine
        else {
            unreachable!()
        };
        let limit = slot.region_limit(device.state_bytes_per_token().saturating_add(8));
        let names = [device.model_id(), &slot.handle, &slot.model_digest];
        let (request, work) = ChatRequest::read(f, fd, limit, &names)?;
        let mut memory = self.qwen_memory_round(slot, sessions, f)?;
        let mut call = peer.register(f.request_id, work)?;
        let branch = if f.op == "session.generate" {
            let mut sessions = sessions.lock().unwrap();
            let branch = sessions.claim(&f.body["session"])?;
            if let Some(round) = &memory {
                sessions.set_binding_params(&f.body["session"], round.params().clone());
            }
            Some(branch)
        } else {
            None
        };
        call.accepted()?;

        let server = Arc::clone(self);
        thread::spawn(move || {
            let slot = &guard.slot;
            #[allow(irrefutable_let_patterns)]
            let LoadedEngine::Qwen35 { device, prompt, .. } = &slot.engine
            else {
                unreachable!()
            };
            let model = ChatModel {
                device,
                prompt,
                budget: &slot.budget,
                prefill: &slot.prefill,
                worker: &slot.worker,
                name: &slot.handle,
            };
            let result = request.run(
                &mut call,
                model,
                branch.as_ref(),
                memory.as_mut(),
                || guard.activity.cancelled(),
                || server.stats(),
            );
            call.finish_chat(result, memory.as_ref(), |call| {
                if branch.as_ref().is_some_and(Branch::cancelled) || guard.activity.cancelled() {
                    call.mark_cancelled();
                }
                drop(branch);
                drop(guard);
                server.stats()
            });
            drop(memory);
        });
        Ok(())
    }

    /// A bound session uses its held grant plus the request's parameter update.
    /// Errors in the session fields are left to the claim.
    #[cfg(feature = "qwen35")]
    fn qwen_memory_round(
        &self,
        slot: &ModelSlot,
        sessions: &Mutex<Sessions<QwenCache>>,
        f: &Frame,
    ) -> std::result::Result<Option<MemoryRound>, Refusal> {
        if f.op != "session.generate" {
            return self.sessionless_memory(slot, f);
        }
        let update = exact_memory_wire::binding_in(&f.body);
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
    fn handle_session(
        self: &Arc<Self>,
        peer: &Arc<Peer>,
        f: &Frame,
        fd: Option<File>,
    ) -> std::result::Result<(), Refusal> {
        let op = f.op.as_str();
        let id = f.request_id;
        let slot = self.resolve_model(&f.body)?;
        let guard = ActiveGuard::enter(slot)?;
        let slot_ref = &guard.slot;
        #[allow(irrefutable_let_patterns)]
        let LoadedEngine::Qwen35 { device, prompt, sessions } = &slot_ref.engine
        else {
            return Err(Refusal::code("unknown_op"));
        };
        let _ticket = peer.session_ticket(f)?;
        if op == "session.create" {
            if let Some(value) = exact_memory_wire::binding_in(&f.body) {
                // A failed grant or missing vocabulary must never leave an open session.
                let request = exact_memory_wire::parse_binding(value)?;
                slot_ref.memory_vocab()?;
                let binding = SessionBinding::open(&self.index, request)?;
                let mut reply = sessions.lock().unwrap().create_bound(&f.body, binding)?;
                drop(guard);
                reply.body["stats"] = self.stats();
                return peer.reply(op, id, reply.body).map_err(Into::into);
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
        let (conversation, snapshot) = session_input(f, fd, limit)?;
        let mut reply = sessions.lock().unwrap().op(device, prompt, op, &f.body, &conversation, &snapshot)?;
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
        peer.session_reply(f, reply, || {
            drop(guard);
            self.stats()
        })
        .map_err(Into::into)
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
