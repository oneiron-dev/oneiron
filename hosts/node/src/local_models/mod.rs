//! Unified host `model.slot` runtime and `pack-local-inference` organ wiring.
//!
//! One portable supervision layer serves both `model.slot.continue` (`LocalPort`) and
//! `local.slot.serve` / `local.slot.describe` (`CompiledBody`) over the exact same persistent
//! worker pool.

mod device;
mod organ;
mod pool;
mod release;
pub mod speculative_prefill;

pub use device::{DeviceHandle, DeviceStats, DeviceWorker, LoadHandles};
pub use organ::{LocalInferenceBody, LocalModelRuntime, ServeError};
pub use pack_local_inference::device_talk::InputEncoding;
pub use pool::{
    GenerateError, GpuLease, GpuLeases, LocalModelPool, PoolSettings, PoolStats, PrefillStats,
    WorkerChannel, WorkerLauncher,
};
pub use release::{
    GGUF_V3_MAGIC, LocalModelCatalog, LocalModelEntry, LocalModelsConfig, ModelLookupError,
    ResolvedModel, RuntimePins, VerifiedRuntime, parse_model_spec, read_and_verify_model_file,
};
pub use speculative_prefill::{
    ConfidenceScore, DraftTelemetry, KvPrefillCache, PrefillGuardrailError, PrefillOutcome,
    PrefillRequest, PrefillTarget, SendConfidenceGate, SpeculativeTier, TIER1_PRESEARCH_THRESHOLD,
    TIER2_LOCAL_KV_PREFILL_THRESHOLD, validate_prefill_request,
};

use crate::Opening;
use core_pack_api::CompiledBody;
use pack_local_inference::leans_on::MODEL_SLOT;
use std::env;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Environment variable naming the local inference runtime executable.
pub const LOCAL_RUNTIME_ENV: &str = "ONEIRON_LOCAL_RUNTIME";
/// Environment variable naming the approved release record JSON for the local runtime.
pub const LOCAL_RELEASE_ENV: &str = "ONEIRON_LOCAL_RELEASE";
/// Vault's weight cache directory, or the original `;` list of `<name>=<path>[:<sha256>]`.
/// Use `--local-model` with a directory, or `--local-weights-cache` with a list.
pub const LOCAL_MODELS_ENV: &str = "ONEIRON_LOCAL_MODELS";
/// Environment variable naming an optional private run root directory for local workers.
pub const LOCAL_RUN_ROOT_ENV: &str = "ONEIRON_LOCAL_RUN_ROOT";
/// Environment variable naming an optional idle unload timeout in seconds (unset = stay loaded).
pub const LOCAL_IDLE_UNLOAD_ENV: &str = "ONEIRON_LOCAL_IDLE_UNLOAD_SECS";

fn parse_models_env(raw: &str) -> (LocalModelsConfig, Vec<String>) {
    let mut cfg = LocalModelsConfig::default();
    let mut warnings = Vec::new();
    let raw = raw.trim();
    if !raw.is_empty() && !raw.contains(['=', ';']) {
        cfg.weights_cache = Some(PathBuf::from(raw));
        return (cfg, warnings);
    }
    for (index, item) in raw.split(';').map(str::trim).enumerate() {
        if item.is_empty() {
            continue;
        }
        match parse_model_spec(item) {
            Ok(entry) => cfg.models.push(entry),
            // The parser's CLI error includes the supplied value or pin.
            Err(_) => warnings.push(format!(
                "{LOCAL_MODELS_ENV} item {} ignored: expected <name>=<path>[:<sha256>]",
                index + 1
            )),
        }
    }
    (cfg, warnings)
}

/// Builds a [`LocalModelsConfig`] from environment variables when present.
pub fn from_env() -> LocalModelsConfig {
    let raw = env::var(LOCAL_MODELS_ENV).unwrap_or_default();
    let (mut cfg, warnings) = parse_models_env(&raw);
    for warning in warnings {
        eprintln!("warning: {warning}");
    }
    let var = |name: &str| env::var_os(name).filter(|v| !v.is_empty());
    cfg.runtime_executable = var(LOCAL_RUNTIME_ENV).map(PathBuf::from);
    cfg.release_record = var(LOCAL_RELEASE_ENV).map(PathBuf::from);
    cfg.run_root = var(LOCAL_RUN_ROOT_ENV).map(PathBuf::from);
    if let Some(raw) = env::var(LOCAL_IDLE_UNLOAD_ENV)
        .ok()
        .filter(|s| !s.is_empty())
        && let Ok(secs) = raw.parse::<u64>()
        && secs > 0
    {
        cfg.idle_unload_timeout = Some(Duration::from_secs(secs));
    }
    cfg
}

pub use from_env as config_from_env;

/// Applies one `--local-*` CLI flag pair to `config`. Returns `None` for unrelated flags.
pub fn apply_cli_flag(
    config: &mut LocalModelsConfig,
    flag: &str,
    val: &str,
) -> Option<Result<(), String>> {
    match flag {
        "--local-runtime" => {
            config.runtime_executable = Some(PathBuf::from(val));
            Some(Ok(()))
        }
        "--local-release" => {
            config.release_record = Some(PathBuf::from(val));
            Some(Ok(()))
        }
        "--local-model" => Some(parse_model_spec(val).map(|entry| config.models.push(entry))),
        "--local-weights-cache" => {
            if val.trim().is_empty() {
                return Some(Err("--local-weights-cache needs a directory".into()));
            }
            config.weights_cache = Some(PathBuf::from(val));
            Some(Ok(()))
        }
        "--local-run-root" => {
            config.run_root = Some(PathBuf::from(val));
            Some(Ok(()))
        }
        "--local-idle-unload-secs" => Some(match val.parse::<u64>() {
            Ok(0) => {
                config.idle_unload_timeout = None;
                Ok(())
            }
            Ok(secs) => {
                config.idle_unload_timeout = Some(Duration::from_secs(secs));
                Ok(())
            }
            Err(_) => Err(format!(
                "--local-idle-unload-secs takes a number of seconds: {val}"
            )),
        }),
        _ => None,
    }
}

/// Configures `opening` with the verified local model runtime ONCE at host configure time.
///
/// When both `runtime_executable` and `release_record` are provided and pass SHA-256 and pin
/// verification, registers ONE shared [`LocalModelRuntime`] as:
/// - the `model.slot` `LocalPort` (`opening.ports.local`), and
/// - the `pack-local-inference` `CompiledBody` (`opening.bodies`).
///
/// Missing files, failed verification or a CUDA release without a lease provider
/// leave the port unavailable. A configured cache still supports fetching weights.
pub fn install_on_opening(opening: &mut Opening, config: &LocalModelsConfig) -> bool {
    let verified = config
        .runtime_executable
        .as_deref()
        .zip(config.release_record.as_deref())
        .and_then(|(exe, record)| VerifiedRuntime::load(exe, record).ok())
        .filter(|release| !release.needs_cuda_lease() || config.gpu_leases.is_some());
    let Some(verified) = verified else {
        opening.ports.local.remove(&MODEL_SLOT);
        ensure_local_body(opening, None, config);
        return false;
    };
    let settings = PoolSettings {
        pages: config.pages,
        step_timeout: config.step_timeout,
        memory_bytes: config.memory_bytes,
        run_root: config.run_root.clone(),
        gpu_leases: config.gpu_leases.clone(),
        idle_unload_timeout: config.idle_unload_timeout,
    };
    let runtime = Arc::new(LocalModelRuntime::native(
        verified,
        config.models.clone(),
        settings,
    ));
    opening.ports.local.insert(MODEL_SLOT, runtime.clone());
    ensure_local_body(opening, Some(runtime), config);
    true
}

fn ensure_local_body(
    opening: &mut Opening,
    runtime: Option<Arc<LocalModelRuntime>>,
    config: &LocalModelsConfig,
) {
    let local_pin = pack_local_inference::declaration().pin();
    let has_local_decl = opening.compiled.iter().any(|d| d.pin() == local_pin);
    if !has_local_decl {
        return;
    }
    opening.bodies.retain(|body| body.pin() != local_pin);
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(
        LocalInferenceBody::with_weights_cache(runtime, config.weights_cache.clone()),
    );
    opening.bodies.push(body);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::child::native::{NativeLaunchSpec, NativePins};
    use crate::child::{CHILD_ENDED, CHILD_REVOKED, PinnedBuild};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::hex;
    use core_base::register::Refusal;
    use core_gate::host::LocalPort;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{BlobHash, Row, RowKey, View, Want};
    use core_pack_api::{
        ActContext, ActInput, Answer, ArmMove, BoundEnvelope, ContentHash, CoreCalls, FarAnswer,
        HeldAct, InnerCall, PortAnswer, PortCall, RequestFrame,
    };
    use pack_local_inference::forms::slot::{
        CallKind, FailureClass, Message, ModelLimits, Part, Role, Route, SlotAnswer, SlotRequest,
    };
    use pack_local_inference::leans_on::{CODEC_LOCAL, MODEL_SLOT};
    use pack_local_inference::organ_entry::TextGenerateAsk;
    use pack_local_inference::this_machine::OrganProcess;
    use pack_local_inference::vault_bytes::{BranchFinish, ContinuationReply, ContinuationRequest};
    use pack_local_inference::{jobs, kinds, ports, verbs, words};
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp};
    use proofs_host::{Machine, decode};
    use ring::digest::{SHA256, digest};
    use serde_json::{Value as JsonValue, json};
    use std::collections::{BTreeMap, VecDeque};
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    #[test]
    fn local_models_directory_and_legacy_list_both_allow_a_cache_and_named_models() {
        let (mut cfg, warnings) = parse_models_env("/vault/cache");
        assert!(warnings.is_empty());
        assert_eq!(cfg.weights_cache, Some(PathBuf::from("/vault/cache")));
        assert!(cfg.models.is_empty());
        apply_cli_flag(&mut cfg, "--local-model", "a=one.gguf")
            .unwrap()
            .unwrap();
        assert_eq!(cfg.models.len(), 1);
        apply_cli_flag(&mut cfg, "--local-weights-cache", "/vault/override")
            .unwrap()
            .unwrap();
        assert_eq!(cfg.weights_cache, Some(PathBuf::from("/vault/override")));
        assert!(parse_models_env("   ").0.weights_cache.is_none());
        assert!(parse_models_env("/vault/cache;").0.weights_cache.is_none());

        let (mut cfg, warnings) = parse_models_env("a=one.gguf;b=two.gguf");
        assert!(warnings.is_empty());
        assert!(cfg.weights_cache.is_none());
        apply_cli_flag(&mut cfg, "--local-weights-cache", "/vault/cache")
            .unwrap()
            .unwrap();
        assert_eq!(cfg.models.len(), 2);
        assert_eq!(cfg.weights_cache, Some(PathBuf::from("/vault/cache")));
    }

    #[test]
    fn local_models_env_parser_reports_invalid_spec_instead_of_silent_drop() {
        let (cfg, warnings) = parse_models_env("a=one.gguf; malformed ; ; b=two.gguf");
        assert_eq!(cfg.models.len(), 2);
        assert_eq!(cfg.models[0].model, "a");
        assert_eq!(cfg.models[1].model, "b");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains(LOCAL_MODELS_ENV));
        assert!(warnings[0].contains("item 2"));
        assert!(!warnings[0].contains("malformed"));
    }

    struct EmptyView;
    impl View for EmptyView {
        fn get(&self, _key: &RowKey) -> Option<Row> {
            None
        }
        fn scan(&self, _table: &Name, _prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    struct NoCore;
    impl CoreCalls for NoCore {
        fn call_verb(&self, _verb: &Name, _input: &[u8]) -> InnerCall {
            panic!("unexpected verb call")
        }
        fn call_port(
            &self,
            _call: &PortCall,
            _request: &[u8],
            _bound: Option<&BoundEnvelope>,
        ) -> PortAnswer {
            panic!("unexpected port call")
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!()
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: core_pack_api::rows::store::ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!()
        }
        fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
            unreachable!()
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn act_random(&self) -> Result<[u8; 32], Refusal> {
            Ok([0u8; 32])
        }
    }

    fn sample_gguf(tag: &[u8]) -> Vec<u8> {
        let mut out = GGUF_V3_MAGIC.to_vec();
        out.extend_from_slice(tag);
        out
    }

    fn write_release_pair(
        dir: &Path,
        exe_bytes: &[u8],
        override_record: impl FnOnce(&mut JsonValue),
    ) -> (PathBuf, PathBuf) {
        let exe = dir.join("neon-decode");
        fs::write(&exe, exe_bytes).expect("write fake executable");
        let sha = hex::encode(digest(&SHA256, exe_bytes).as_ref());
        let mut record = json!({
            "executable": "neon-decode",
            "target": "x86_64-unknown-linux-gnu",
            "sha256": sha,
            "bytes": exe_bytes.len(),
            "version": "0.1.0",
            "features": "mini,lean,room-turn",
            "kernel_sha256": sha,
            "library_version": "f32/1",
            "runtime": "neon-decode/0.1.0/test",
            "backend": "cpu",
        });
        override_record(&mut record);
        let rec_path = dir.join("RELEASE-RECORD.json");
        fs::write(&rec_path, serde_json::to_vec(&record).unwrap()).expect("write release record");
        (exe, rec_path)
    }

    fn test_runtime_pins() -> RuntimePins {
        RuntimePins {
            runtime: "neon-decode/0.1.0/mock".into(),
            features: "mini,lean".into(),
            backend: "cpu".into(),
            library_version: "f32/1".into(),
            kernel_sha256: "a".repeat(64),
        }
    }

    fn test_verified_runtime() -> VerifiedRuntime {
        VerifiedRuntime::for_test(
            PinnedBuild {
                hash: ContentHash::of(b"mock-neon-exe"),
                program: PathBuf::from("/mock/neon-decode"),
                args: Vec::new(),
            },
            test_runtime_pins(),
        )
    }

    struct MockWorkerState {
        alive: AtomicBool,
        revoked: Arc<AtomicBool>,
        die_on_generate_calls: AtomicUsize,
        generates: Mutex<Vec<(ContentHash, JsonValue)>>,
        on_generate: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        pid: u32,
        epoch: String,
        pins: NativePins,
        worker_json: JsonValue,
        outbound: Mutex<VecDeque<Vec<u8>>>,
    }

    struct MockChannel {
        state: Arc<MockWorkerState>,
    }

    impl WorkerChannel for MockChannel {
        fn send_frame(&mut self, payload: &[u8]) -> Result<(), Refusal> {
            if self.state.revoked.load(Ordering::SeqCst) {
                return Err(Refusal::new(CHILD_REVOKED, "revoked"));
            }
            if !self.state.alive.load(Ordering::SeqCst) {
                return Err(Refusal::new(CHILD_ENDED, "worker dead"));
            }
            let frame: JsonValue = serde_json::from_slice(payload).expect("valid outgoing json");
            let req_id = frame["request_id"].as_u64().unwrap();
            let op = frame["op"].as_str().unwrap();
            let reply = match op {
                "hello" if self.state.pins.model == "device" => json!({
                    "v": 1, "op": "hello", "request_id": req_id,
                    "epoch": self.state.epoch, "body": {"mode": "device"}
                }),
                "hello" => json!({
                    "v": 1,
                    "op": "hello",
                    "request_id": req_id,
                    "epoch": self.state.epoch,
                    "body": {
                        "schema": 1,
                        "model": self.state.pins.model,
                        "epoch": self.state.epoch,
                        "capabilities": { "input_encodings": ["text_json"] },
                        "worker": self.state.worker_json,
                    }
                }),
                "drain" => json!({
                    "v": 1,
                    "op": "drained",
                    "request_id": req_id,
                    "epoch": self.state.epoch,
                    "body": { "drained": true }
                }),
                "shutdown" => json!({
                    "v": 1,
                    "op": "shutdown",
                    "request_id": req_id,
                    "epoch": self.state.epoch,
                    "body": {}
                }),
                other => panic!("unexpected mock op {other}"),
            };
            self.state
                .outbound
                .lock()
                .unwrap()
                .push_back(serde_json::to_vec(&reply).unwrap());
            Ok(())
        }

        fn send_frame_with_region(
            &mut self,
            payload: &[u8],
            region_bytes: &[u8],
        ) -> Result<(), Refusal> {
            if self.state.revoked.load(Ordering::SeqCst) {
                return Err(Refusal::new(CHILD_REVOKED, "revoked"));
            }
            if !self.state.alive.load(Ordering::SeqCst) {
                return Err(Refusal::new(CHILD_ENDED, "worker dead"));
            }
            let frame: JsonValue = serde_json::from_slice(payload).expect("valid generate json");
            let req_id = frame["request_id"].as_u64().unwrap();
            let region: JsonValue = serde_json::from_slice(region_bytes).expect("text_json region");
            let text = region["text"].as_str().unwrap_or("");
            let is_probe = req_id == 2 && text.is_empty();
            if !is_probe {
                self.state.generates.lock().unwrap().push((
                    ContentHash::of(text.as_bytes()),
                    frame["body"]["params"].clone(),
                ));
                if let Some(on_generate) = self.state.on_generate.lock().unwrap().take() {
                    on_generate();
                }
            }
            if !is_probe && self.state.die_on_generate_calls.load(Ordering::SeqCst) > 0 {
                self.state
                    .die_on_generate_calls
                    .fetch_sub(1, Ordering::SeqCst);
                self.state.alive.store(false, Ordering::SeqCst);
                return Err(Refusal::new(CHILD_ENDED, "simulated mid-call crash"));
            }
            if self.state.pins.model == "device" {
                let refused = json!({
                    "v": 1, "op": "refused", "request_id": req_id,
                    "epoch": self.state.epoch, "body": {"code": "not_loaded"}
                });
                self.state
                    .outbound
                    .lock()
                    .unwrap()
                    .push_back(serde_json::to_vec(&refused).unwrap());
                return Ok(());
            }
            let max_tokens = frame["body"]["params"]["max_tokens"].as_u64().unwrap_or(1);
            let out_tokens = if is_probe { 1 } else { max_tokens.min(4) };
            let content = if is_probe {
                "ok".to_string()
            } else {
                format!("echo:{text}:pid={}", self.state.pid)
            };
            let accepted = json!({
                "v": 1,
                "op": "accepted",
                "request_id": req_id,
                "epoch": self.state.epoch,
                "body": {}
            });
            let final_ev = json!({
                "v": 1,
                "op": "final",
                "request_id": req_id,
                "epoch": self.state.epoch,
                "body": {
                    "outcome": "done",
                    "model": self.state.pins.model,
                    "message": { "role": "assistant", "content": content },
                    "finish_reason": "length",
                    "usage": {
                        "prompt_tokens": 2,
                        "completion_tokens": out_tokens,
                        "total_tokens": 2 + out_tokens,
                        "inference_calls": [{
                            "worker": self.state.worker_json,
                            "output_tokens": out_tokens,
                            "end_reason": "length",
                            "ttft_us": 100
                        }]
                    }
                }
            });
            self.state
                .outbound
                .lock()
                .unwrap()
                .push_back(serde_json::to_vec(&accepted).unwrap());
            self.state
                .outbound
                .lock()
                .unwrap()
                .push_back(serde_json::to_vec(&final_ev).unwrap());
            Ok(())
        }

        fn recv_frame(&mut self, _timeout: Duration) -> Result<Vec<u8>, Refusal> {
            if self.state.revoked.load(Ordering::SeqCst) {
                return Err(Refusal::new(CHILD_REVOKED, "revoked"));
            }
            if !self.state.alive.load(Ordering::SeqCst) {
                return Err(Refusal::new(CHILD_ENDED, "worker dead"));
            }
            self.state
                .outbound
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| Refusal::new(CHILD_ENDED, "no queued frame"))
        }

        fn is_alive(&self) -> bool {
            self.state.alive.load(Ordering::SeqCst) && !self.state.revoked.load(Ordering::SeqCst)
        }

        fn process_id(&self) -> u32 {
            self.state.pid
        }

        fn guest_id(&self) -> Option<u32> {
            Some(self.state.pid + 1000)
        }

        fn reap(self: Box<Self>) -> Result<(), Refusal> {
            self.state.alive.store(false, Ordering::SeqCst);
            Ok(())
        }
    }

    struct MockLauncher {
        next_pid: AtomicU32,
        spawns: AtomicUsize,
        revoked: Arc<AtomicBool>,
        live: Mutex<Vec<Arc<MockWorkerState>>>,
        crash_next_generate: AtomicUsize,
    }

    impl MockLauncher {
        fn new() -> Self {
            Self {
                next_pid: AtomicU32::new(100),
                spawns: AtomicUsize::new(0),
                revoked: Arc::new(AtomicBool::new(false)),
                live: Mutex::new(Vec::new()),
                crash_next_generate: AtomicUsize::new(0),
            }
        }

        fn kill_all_workers(&self) {
            for worker in self.live.lock().unwrap().iter() {
                worker.alive.store(false, Ordering::SeqCst);
            }
        }

        fn kill_pid(&self, pid: u32) {
            for worker in self.live.lock().unwrap().iter() {
                if worker.pid == pid {
                    worker.alive.store(false, Ordering::SeqCst);
                }
            }
        }

        fn arm_mid_call_crash(&self, pid: u32) {
            for worker in self.live.lock().unwrap().iter() {
                if worker.pid == pid {
                    worker.die_on_generate_calls.store(1, Ordering::SeqCst);
                }
            }
        }
    }

    impl WorkerLauncher for MockLauncher {
        fn serve(
            &self,
            _spec: &NativeLaunchSpec,
            pins: &NativePins,
            _model_bytes: &[u8],
        ) -> Result<Box<dyn WorkerChannel>, Refusal> {
            if self.revoked.load(Ordering::SeqCst) {
                return Err(Refusal::new(CHILD_REVOKED, "grant revoked"));
            }
            let pid = self.next_pid.fetch_add(1, Ordering::SeqCst);
            self.spawns.fetch_add(1, Ordering::SeqCst);
            let epoch = format!("{pid:032x}");
            let mut identity = serde_json::to_value(pins).unwrap();
            identity["backend_epoch"] = json!(epoch);
            let worker_json = json!({
                "kind": "neon-decode",
                "backend": pins.backend,
                "identity": identity,
                "build_evidence": "unknown",
            });
            let die_on_gen = self.crash_next_generate.swap(0, Ordering::SeqCst);
            let state = Arc::new(MockWorkerState {
                alive: AtomicBool::new(true),
                revoked: Arc::clone(&self.revoked),
                die_on_generate_calls: AtomicUsize::new(die_on_gen),
                generates: Mutex::default(),
                on_generate: Mutex::default(),
                pid,
                epoch,
                pins: pins.clone(),
                worker_json,
                outbound: Mutex::new(VecDeque::new()),
            });
            self.live.lock().unwrap().push(Arc::clone(&state));
            Ok(Box::new(MockChannel { state }))
        }

        fn serve_device(&self, spec: &NativeLaunchSpec) -> Result<Box<dyn WorkerChannel>, Refusal> {
            let mut pins = test_verified_runtime().pins_for_model(BlobHash::of(b"device"));
            pins.model = "device".into();
            self.serve(spec, &pins, &[])
        }

        fn revoke(&self, _grant: &Id) -> usize {
            self.revoked.store(true, Ordering::SeqCst);
            let live = self.live.lock().unwrap();
            let mut count = 0;
            for worker in live.iter() {
                if worker.alive.swap(false, Ordering::SeqCst) {
                    count += 1;
                }
            }
            count
        }
    }

    fn model_file(machine: &Machine, bytes: &[u8]) -> LocalModelEntry {
        let path = machine.folder().join("local-a.gguf");
        fs::write(&path, bytes).unwrap();
        parse_model_spec(&format!("local-a={}", path.display())).unwrap()
    }

    fn slot_request() -> SlotRequest {
        SlotRequest {
            kind: CallKind::Generate,
            model: "local-a".into(),
            route: Route {
                provider: "this-machine".into(),
                codec: CODEC_LOCAL.into(),
                host: None,
                base_path: String::new(),
                login: None,
            },
            messages: vec![Message {
                role: Role::User,
                parts: vec![Part::Text {
                    text: "hello".into(),
                    signature: None,
                }],
            }],
            tools: Vec::new(),
            params: BTreeMap::from([("max_tokens".into(), "4".into())]),
            provider_options: BTreeMap::new(),
            schema: None,
            deadline: None,
            limits: ModelLimits::default(),
            voice: None,
            raw_controls: Vec::new(),
        }
    }

    // One GPU. A second acquisition fails while the first worker is alive, so
    // crash recovery also proves release happened before the replacement launch.
    struct TestGpu {
        busy: Arc<AtomicBool>,
        acquired: AtomicUsize,
        released: std::sync::mpsc::Sender<()>,
    }

    struct Reservation(Arc<AtomicBool>, std::sync::mpsc::Sender<()>);

    impl Drop for Reservation {
        fn drop(&mut self) {
            assert!(self.0.swap(false, Ordering::SeqCst));
            let _ = self.1.send(());
        }
    }

    impl GpuLeases for TestGpu {
        fn acquire(&self, bytes: u64) -> Result<GpuLease, Refusal> {
            assert_eq!(bytes, PoolSettings::default().memory_bytes);
            if self.busy.swap(true, Ordering::SeqCst) {
                return Err(Refusal::new(pack_gpu_jobs::words::DEVICE_BUSY, "busy"));
            }
            self.acquired.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Reservation(
                self.busy.clone(),
                self.released.clone(),
            )))
        }
    }

    fn test_gpu() -> (Arc<TestGpu>, std::sync::mpsc::Receiver<()>) {
        let (released, rx) = std::sync::mpsc::channel();
        let gpu = TestGpu {
            busy: Arc::default(),
            acquired: AtomicUsize::new(0),
            released,
        };
        (Arc::new(gpu), rx)
    }

    fn test_pool(
        launcher: &Arc<MockLauncher>,
        backend: &str,
        gpu: Option<Arc<TestGpu>>,
    ) -> LocalModelPool {
        let mut runtime = test_verified_runtime();
        runtime.pins.backend = backend.into();
        LocalModelPool::with_launcher(
            launcher.clone(),
            runtime,
            id("test-grant"),
            PoolSettings {
                gpu_leases: gpu.map(|provider| provider as Arc<dyn GpuLeases>),
                ..PoolSettings::default()
            },
        )
    }

    fn draw(pool: &LocalModelPool) -> Result<(), GenerateError> {
        pool.generate(
            BlobHash::of(b"model"),
            Box::new(|| Ok(b"model".to_vec())),
            generate_ask(),
        )
        .map(|_| ())
    }

    fn prefill_request() -> PrefillRequest {
        PrefillRequest {
            target: PrefillTarget::LocalModel {
                model_hash: BlobHash::of(b"model"),
            },
            scope_digest: *id("thread-a").as_bytes(),
            prompt: "Ready for café?".into(),
            confidence: ConfidenceScore {
                p_send: 0.75,
                tier: SpeculativeTier::Tier2LocalKvPrefill,
            },
            read_only: true,
            write_tools_present: false,
        }
    }

    #[test]
    fn speculative_prefill_rejects_unsafe_drafts_before_admission() {
        use PrefillGuardrailError::*;

        let launcher = Arc::new(MockLauncher::new());
        let pool = test_pool(&launcher, "cpu", None);
        let reject = |request, error| {
            assert_eq!(
                pool.try_prefill(request),
                Ok(PrefillOutcome::Rejected(error))
            );
        };
        for target in [
            PrefillTarget::CloudApi {
                provider: "cloud".into(),
            },
            PrefillTarget::RemoteEndpoint {
                host: "remote".into(),
            },
        ] {
            reject(
                PrefillRequest {
                    target,
                    ..prefill_request()
                },
                CloudSpeculationDisallowed,
            );
        }
        assert_eq!(pool.stats(), PoolStats::default());
        assert_eq!(launcher.spawns.load(Ordering::SeqCst), 0);

        draw(&pool).unwrap();
        let worker = launcher.live.lock().unwrap()[0].clone();
        let before = pool.stats();
        reject(
            PrefillRequest {
                read_only: false,
                ..prefill_request()
            },
            WriteToolsDisallowed,
        );
        reject(
            PrefillRequest {
                write_tools_present: true,
                ..prefill_request()
            },
            WriteToolsDisallowed,
        );
        for p_send in [0.749, f32::NAN, f32::INFINITY, 1.01] {
            let mut req = prefill_request();
            req.confidence.p_send = p_send;
            reject(req, BelowThreshold);
        }
        let mut wrong_tier = prefill_request();
        wrong_tier.confidence.tier = SpeculativeTier::Tier1Presearch;
        reject(wrong_tier, BelowThreshold);
        for prompt in [
            String::new(),
            "é".repeat(pool::MAX_PREFILL_PROMPT_BYTES / 2 + 1),
        ] {
            reject(
                PrefillRequest {
                    prompt,
                    ..prefill_request()
                },
                PromptBounds,
            );
        }
        assert_eq!(worker.generates.lock().unwrap().len(), 1);
        assert_eq!(pool.stats(), before);
    }

    #[test]
    fn speculative_prefill_never_starts_or_leases_a_cold_worker() {
        let launcher = Arc::new(MockLauncher::new());
        let (gpu, _) = test_gpu();
        let pool = test_pool(&launcher, "cuda", Some(gpu.clone()));
        assert_eq!(
            pool.try_prefill(prefill_request()),
            Ok(PrefillOutcome::SkippedWorkerCold)
        );
        let stats = pool.stats();
        assert_eq!(stats.spawns, 0);
        assert_eq!(stats.prefills.skipped_cold, 1);
        assert_eq!(gpu.acquired.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn speculative_prefill_warms_one_token_once_per_scope_and_exact_prompt() {
        let launcher = Arc::new(MockLauncher::new());
        let pool = test_pool(&launcher, "cpu", None);
        draw(&pool).unwrap();
        let worker = launcher.live.lock().unwrap()[0].clone();
        let mut req = prefill_request();
        let warm = PrefillOutcome::Warmed {
            prompt_bytes: req.prompt.len(),
        };
        assert_eq!(pool.try_prefill(req.clone()), Ok(warm));
        {
            let calls = worker.generates.lock().unwrap();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[1].0, ContentHash::of(req.prompt.as_bytes()));
            assert_eq!(
                calls[1].1,
                json!({ "temperature": 0.0, "max_tokens": 1, "seed": 0 })
            );
        }
        assert_eq!(pool.try_prefill(req.clone()), Ok(PrefillOutcome::DedupHit));
        assert_eq!(worker.generates.lock().unwrap().len(), 2);
        req.scope_digest = *id("thread-b").as_bytes();
        assert_eq!(pool.try_prefill(req.clone()), Ok(warm));
        req.prompt = req.prompt.replace('?', "!");
        assert_eq!(pool.try_prefill(req), Ok(warm));
        assert_eq!(worker.generates.lock().unwrap().len(), 4);
        let stats = pool.stats();
        assert_eq!(stats.spawns, 1);
        assert_eq!(stats.prefills.prefills_attempted, 4);
        assert_eq!(stats.prefills.prefills_completed, 3);
        assert_eq!(stats.prefills.prefills_dedup_hit, 1);
    }

    #[test]
    fn speculative_prefill_follows_worker_eviction_idle_unload_and_crash_recovery() {
        let launcher = Arc::new(MockLauncher::new());
        let pool = test_pool(&launcher, "cpu", None);
        let hash = BlobHash::of(b"model");
        let warm_after_draw = || {
            draw(&pool).unwrap();
            assert!(matches!(
                pool.try_prefill(prefill_request()),
                Ok(PrefillOutcome::Warmed { .. })
            ));
        };
        warm_after_draw();
        assert!(pool.evict_model(hash));
        warm_after_draw();
        pool.set_idle_unload_timeout(Some(Duration::ZERO));
        pool.set_idle_unload_timeout(None);
        warm_after_draw();
        launcher.arm_mid_call_crash(pool.stats().worker_pids[&hash].0);
        warm_after_draw(); // normal generation restarted the worker
        launcher.arm_mid_call_crash(pool.stats().worker_pids[&hash].0);
        let mut edited = prefill_request();
        edited.prompt.push('!');
        assert_eq!(
            pool.try_prefill(edited),
            Ok(PrefillOutcome::SkippedWorkerBusy)
        );
        assert_eq!(pool.stats().spawns, 4); // speculative calls never restart a worker
        warm_after_draw();
        launcher.kill_all_workers();
        assert_eq!(
            pool.try_prefill(prefill_request()),
            Ok(PrefillOutcome::SkippedWorkerCold)
        );
        assert_eq!(pool.stats().spawns, 5);
    }

    #[test]
    fn speculative_prefill_skips_a_busy_pool_and_propagates_in_flight_revocation() {
        let launcher = Arc::new(MockLauncher::new());
        let pool = test_pool(&launcher, "cpu", None);
        draw(&pool).unwrap();
        let worker = launcher.live.lock().unwrap()[0].clone();
        let (sent, started) = std::sync::mpsc::channel();
        let (resume, paused) = std::sync::mpsc::channel();
        *worker.on_generate.lock().unwrap() = Some(Box::new(move || {
            sent.send(()).unwrap();
            paused.recv_timeout(Duration::from_secs(5)).unwrap();
        }));
        std::thread::scope(|scope| {
            let attempt = scope.spawn(|| pool.try_prefill(prefill_request()));
            started.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(
                pool.try_prefill(prefill_request()),
                Ok(PrefillOutcome::SkippedWorkerBusy)
            );
            assert_eq!(pool.revoke(), 1);
            resume.send(()).unwrap();
            assert!(
                matches!(attempt.join().unwrap(), Err(GenerateError::Revoked(r)) if r.word == CHILD_REVOKED)
            );
        });
        assert_eq!(worker.generates.lock().unwrap().len(), 2);
        assert_eq!(launcher.spawns.load(Ordering::SeqCst), 1);
        assert_eq!(pool.stats().prefills.prefills_completed, 0);
        assert!(matches!(
            pool.try_prefill(prefill_request()),
            Err(GenerateError::Revoked(_))
        ));
    }

    #[test]
    fn cuda_configuration_requires_a_provider_but_does_not_book_until_launch() {
        let machine = Machine::new();
        let (exe, record) = write_release_pair(machine.folder(), b"binary", |r| {
            r["backend"] = json!("cuda");
        });
        let mut config = LocalModelsConfig {
            runtime_executable: Some(exe),
            release_record: Some(record),
            ..Default::default()
        };
        let mut opening =
            Opening::on_this_machine(machine.folder().join("data"), machine.folder().join("keys"));
        assert!(!install_on_opening(&mut opening, &config));
        assert!(!opening.ports.local.contains_key(&MODEL_SLOT));
        let (gpu, _) = test_gpu();
        config.gpu_leases = Some(gpu.clone());
        assert!(install_on_opening(&mut opening, &config));
        assert!(opening.ports.local.contains_key(&MODEL_SLOT));
        assert_eq!(gpu.acquired.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn cuda_admission_precedes_launch_and_cpu_never_reserves() {
        let launcher = Arc::new(MockLauncher::new());
        let (gpu, _) = test_gpu();
        let missing = test_pool(&launcher, "cuda", None);
        assert!(matches!(draw(&missing), Err(GenerateError::NotReady(_))));
        gpu.busy.store(true, Ordering::SeqCst);
        let denied = test_pool(&launcher, "cuda", Some(gpu.clone()));
        assert!(matches!(draw(&denied), Err(GenerateError::NotReady(_))));
        assert_eq!(launcher.spawns.load(Ordering::SeqCst), 0);
        let cpu = test_pool(&launcher, "cpu", Some(gpu.clone()));
        draw(&cpu).unwrap();
        let metal = test_pool(&launcher, "metal", Some(gpu.clone()));
        metal.set_device(Box::new(|_| Ok(())));
        let call = pack_local_inference::device_talk::DeviceCall::of(
            &slot_request(),
            InputEncoding::TextJson,
        )
        .unwrap();
        metal.talk(call, None).unwrap();
        assert_eq!(gpu.acquired.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn cuda_lease_survives_reuse_and_returns_on_crash_evict_and_shutdown() {
        let launcher = Arc::new(MockLauncher::new());
        let (gpu, releases) = test_gpu();
        let pool = test_pool(&launcher, "cuda", Some(gpu.clone()));
        let hash = BlobHash::of(b"model");
        draw(&pool).unwrap();
        draw(&pool).unwrap();
        assert_eq!(gpu.acquired.load(Ordering::SeqCst), 1);
        assert!(gpu.busy.load(Ordering::SeqCst));
        launcher.arm_mid_call_crash(pool.stats().worker_pids[&hash].0);
        draw(&pool).unwrap();
        assert_eq!(gpu.acquired.load(Ordering::SeqCst), 2);
        assert!(pool.evict_model(hash));
        assert!(!gpu.busy.load(Ordering::SeqCst));
        draw(&pool).unwrap();
        drop(pool);
        assert!(!gpu.busy.load(Ordering::SeqCst));
        assert_eq!(releases.try_iter().count(), 3);
    }

    #[test]
    fn cuda_lease_returns_even_on_a_quiet_crash_and_a_failed_start() {
        let launcher = Arc::new(MockLauncher::new());
        let (gpu, releases) = test_gpu();
        let pool = test_pool(&launcher, "cuda", Some(gpu.clone()));
        draw(&pool).unwrap();
        launcher.kill_all_workers();
        // No pool command (even stats) and idle unload is disabled.
        releases.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!gpu.busy.load(Ordering::SeqCst));
        draw(&pool).unwrap();
        pool.set_idle_unload_timeout(Some(Duration::from_millis(1)));
        releases.recv_timeout(Duration::from_secs(5)).unwrap();
        pool.set_idle_unload_timeout(None);
        draw(&pool).unwrap();
        pool.revoke();
        releases.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(draw(&pool), Err(GenerateError::Revoked(_))));
        assert!(!gpu.busy.load(Ordering::SeqCst));
    }

    #[test]
    fn device_worker_keeps_one_cuda_lease_until_stream_loss_or_stop() {
        use pack_local_inference::device_talk::{DeviceCall, Ended};

        let launcher = Arc::new(MockLauncher::new());
        let (gpu, releases) = test_gpu();
        let pool = test_pool(&launcher, "cuda", Some(gpu.clone()));
        pool.set_device(Box::new(|_| Ok(())));
        let call = DeviceCall::of(&slot_request(), InputEncoding::TextJson).unwrap();
        // A clean request refusal leaves the process and its lease standing.
        for _ in 0..2 {
            assert!(matches!(
                pool.talk(call.clone(), None),
                Ok(Ended::NotServed(_))
            ));
        }
        assert_eq!(gpu.acquired.load(Ordering::SeqCst), 1);
        assert!(gpu.busy.load(Ordering::SeqCst));
        let pid = launcher.live.lock().unwrap()[0].pid;
        launcher.arm_mid_call_crash(pid);
        assert!(matches!(
            pool.talk(call.clone(), None),
            Ok(Ended::NotServed(_))
        ));
        assert!(!gpu.busy.load(Ordering::SeqCst));
        pool.talk(call, None).unwrap();
        assert!(gpu.busy.load(Ordering::SeqCst));
        assert!(pool.evict(pool::WorkerKey::Device));
        assert!(!gpu.busy.load(Ordering::SeqCst));
        assert_eq!(releases.try_iter().count(), 2);
    }

    #[test]
    fn failed_device_load_returns_the_reservation() {
        use pack_local_inference::device_talk::DeviceCall;

        let launcher = Arc::new(MockLauncher::new());
        let (gpu, releases) = test_gpu();
        let pool = test_pool(&launcher, "cuda", Some(gpu.clone()));
        let busy = gpu.busy.clone();
        pool.set_device(Box::new(move |_| {
            assert!(busy.load(Ordering::SeqCst));
            Err(Refusal::new(CHILD_ENDED, "failed load"))
        }));
        let call = DeviceCall::of(&slot_request(), InputEncoding::TextJson).unwrap();
        assert!(matches!(
            pool.talk(call, None),
            Err(GenerateError::NotReady(_))
        ));
        assert!(!gpu.busy.load(Ordering::SeqCst));
        assert_eq!(releases.try_iter().count(), 1);
    }

    fn generate_ask() -> TextGenerateAsk {
        TextGenerateAsk {
            text: "hello".into(),
            temperature: 0.0,
            top_k: None,
            top_p: None,
            max_tokens: 4,
            seed: None,
        }
    }

    #[test]
    fn release_verification_admits_cpu_cuda_and_metal_and_rejects_unknown_backend() {
        let machine = Machine::new();
        for backend in ["cpu", "cuda", "metal"] {
            let (exe, record) = write_release_pair(machine.folder(), b"binary", |r| {
                r["backend"] = json!(backend);
            });
            let verified = VerifiedRuntime::load(&exe, &record).unwrap();
            let pins = verified.pins_for_model(BlobHash::of(b"model"));
            assert_eq!(pins.backend, backend);

            fs::write(&exe, b"broken").unwrap();
            let error = VerifiedRuntime::load(&exe, &record).unwrap_err();
            assert!(error.contains("sha256 mismatch"));
        }
        for backend in ["unknown-backend", "unknown", ""] {
            let (exe, record) = write_release_pair(machine.folder(), b"binary", |r| {
                r["backend"] = json!(backend);
            });
            let error = VerifiedRuntime::load(&exe, &record).unwrap_err();
            assert!(error.contains("backend") && error.contains(backend));
        }
    }

    #[test]
    fn describe_models_tracks_live_pool_epoch_and_stops_advertising_after_revoke() {
        let machine = Machine::new();
        let model = model_file(&machine, &sample_gguf(b"first"));
        let launcher = Arc::new(MockLauncher::new());
        let runtime = LocalModelRuntime::with_launcher(
            launcher.clone(),
            test_verified_runtime(),
            id("grant"),
            vec![model.clone()],
            PoolSettings::default(),
        )
        .with_device(
            vec![DeviceHandle {
                handle: "device".into(),
                encoding: InputEncoding::TextJson,
            }],
            Box::new(|_| Ok(())),
        );
        let ready_epoch = || {
            let described = runtime.describe_models();
            assert_eq!(described.models.len(), 2);
            assert!(described.models.iter().all(|line| line.ready));
            let OrganProcess::Ready { epoch } = runtime.process() else {
                panic!("active runtime not ready");
            };
            epoch
        };
        let serve = || {
            runtime
                .serve_named_model(&model.model, generate_ask(), None)
                .unwrap()
        };
        assert_eq!(ready_epoch(), 1);
        assert_eq!(runtime.stats().spawns, 0);
        serve();
        let warm = ready_epoch();
        serve();
        assert_eq!(ready_epoch(), warm);
        launcher.kill_all_workers();
        serve();
        let recovered = ready_epoch();
        assert!(recovered > warm);

        fs::write(&model.path, sample_gguf(b"replacement")).unwrap();
        serve();
        let rebound = ready_epoch();
        assert!(rebound > recovered);
        assert_eq!(runtime.stats().active_workers, 1);
        runtime.apply_idle_timeout(Some(Duration::ZERO));
        assert_eq!(runtime.stats().active_workers, 0);
        assert!(ready_epoch() > rebound);

        runtime.revoke();
        assert_eq!(runtime.process(), OrganProcess::NotStarted);
        let revoked = runtime.describe_models();
        assert_eq!(revoked.models.len(), 2);
        assert!(revoked.models.iter().all(|line| !line.ready));
    }

    #[test]
    fn weights_want_arms_fetch_and_fetch_verifies_sha256_and_handles_mismatch_and_drop_disarms() {
        use pack_local_inference::declaration::WEIGHTS_SOURCE_HOST;
        use pack_local_inference::forms::{
            Licence, ModelPin, PinnedFile, WantAsked, WeightsNamed, WeightsRow, WeightsSource,
            WeightsState,
        };
        use pack_local_inference::weights_pin::fetch_path;

        let machine = Machine::new();
        let bytes = sample_gguf(b"weights");
        let model = model_file(&machine, &bytes);
        let runtime = Arc::new(LocalModelRuntime::with_launcher(
            Arc::new(MockLauncher::new()),
            test_verified_runtime(),
            id("grant"),
            vec![model.clone()],
            PoolSettings::default(),
        ));
        let cache = machine.folder().join("weights");
        let body =
            LocalInferenceBody::with_weights_cache(Some(runtime.clone()), Some(cache.clone()));
        let place = Place::whole_world(id("home"));
        let cx = call_of_a_person(place, machine.now(), BTreeMap::new());
        let http = |status, body: &[u8]| {
            PortAnswer::Answered(
                FarAnswer {
                    status,
                    body: body.to_vec(),
                    ..FarAnswer::default()
                }
                .encode(),
            )
        };
        let card = http(200, b"---\nlicense: apache-2.0\n---\n");
        let mut lab = BodyAlone::new(&body, cx, Rows::default(), [card.clone()]);
        let licence = b"licence text";
        let file = |path: &str, body: &[u8]| PinnedFile {
            path: path.into(),
            sha256: hex::encode(digest(&SHA256, body).as_ref()),
            bytes: body.len() as u64,
        };
        let mut want = WantAsked {
            pin: ModelPin {
                model: model.model.clone(),
                source: WeightsSource {
                    repo: "example-org/local-a".into(),
                    revision: "a".repeat(40),
                },
                files: vec![file("LICENSE", licence), file("local-a.gguf", &bytes)],
                licence: Licence {
                    id: "apache-2.0".into(),
                    file: "LICENSE".into(),
                },
            },
            licence_yes: None,
        };
        let written = |answer: &Answer| {
            let [Want::Put(draft)] = answer.batch.wants.as_slice() else {
                panic!("expected one weights row");
            };
            let (key, stored) = draft.clone().stamped(&stamp("weights"));
            let row = stored.read_in_form::<WeightsRow>().unwrap();
            let named: WeightsNamed = decode(&answer.output);
            assert_eq!(
                key,
                RowKey::new(kinds::WEIGHTS, named.pin_digest.as_bytes())
            );
            assert_eq!(stored.place, place);
            assert_eq!(row.pin_digest, named.pin_digest);
            assert_eq!(row.state, named.state);
            (key, stored, row)
        };
        let wanted = lab.call(&verbs::WANT, encode(&want)).unwrap();
        let (key, stored, row) = written(&wanted);
        assert_eq!(row.state, WeightsState::Wanted);
        assert_eq!(
            wanted.arms,
            [ArmMove::Arm {
                job: jobs::FETCH,
                about: key.clone(),
                due_at: lab.cx.at,
            }]
        );
        let subject = encode(&key);
        let direct = row.pin_digest.as_bytes().to_vec();

        // A valid pin substituted under another pin's key must not reach disk or the source.
        let mut other = row.clone();
        other.pin.files[1].bytes += 1;
        let wrong =
            core_pack_api::rows::store::Draft::in_form(key.clone(), kinds::WEIGHTS, place, &other)
                .unwrap()
                .stamped(&stamp("weights"));
        lab.rows.0.insert(wrong.0, wrong.1);
        lab.ports.borrow_mut().clear();
        let error = lab.call(&jobs::FETCH, subject.clone()).unwrap_err();
        assert_eq!(error.word, words::PIN_REFUSED);
        assert!(lab.ports.borrow().is_empty());
        assert!(!cache.exists());
        lab.rows.0.insert(key.clone(), stored);

        let no_cache = LocalInferenceBody::unavailable();
        let no_cache_lab = BodyAlone::new(
            &no_cache,
            call_of_a_person(place, machine.now(), BTreeMap::new()),
            lab.rows.clone(),
            [],
        );
        let error = no_cache_lab
            .call(&jobs::FETCH, subject.clone())
            .unwrap_err();
        assert_eq!(error.word, words::NOT_READY);
        assert!(no_cache_lab.ports.borrow().is_empty());

        let dir = cache.join(&row.pin_digest);
        let cached = dir.join("local-a.gguf");
        // A held, unavailable or refused file publishes no partial data or Present row.
        let held = HeldAct(id("waiting"));
        lab.answers
            .borrow_mut()
            .extend([http(200, licence), PortAnswer::Held(held)]);
        let waiting = lab.call(&jobs::FETCH, subject.clone()).unwrap();
        assert_eq!(waiting.waits_on, Some(held));
        assert!(waiting.batch.is_empty());
        assert_eq!(fs::read(dir.join("LICENSE")).unwrap(), licence);
        assert!(!cached.exists());
        let refusal = Refusal::new(words::PIN_REFUSED, "source refused");
        for (answer, word) in [
            (http(503, &bytes), words::NOT_READY),
            (PortAnswer::Answered(Vec::new()), words::NOT_READY),
            (PortAnswer::Refused(refusal), words::PIN_REFUSED),
        ] {
            lab.answers.borrow_mut().push_back(answer);
            let error = lab.call(&jobs::FETCH, subject.clone()).unwrap_err();
            assert_eq!(error.word, word);
        }

        let mut tampered = bytes.clone();
        tampered[0] ^= 1;
        lab.answers.borrow_mut().push_back(http(200, &tampered));
        let failed = lab.call(&jobs::FETCH, direct.clone()).unwrap();
        let mismatch = WeightsState::Failed {
            word: "local.hash_mismatch".into(),
            file: Some("local-a.gguf".into()),
        };
        assert_eq!(written(&failed).2.state, mismatch);

        assert!(!cached.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // Even a Present row must fetch every file again after losing the cache.
        for args in [subject, direct.clone()] {
            fs::remove_dir_all(&dir).unwrap();
            lab.ports.borrow_mut().clear();
            lab.answers
                .borrow_mut()
                .extend([http(200, licence), http(206, &bytes)]);
            let fetched = lab.call(&jobs::FETCH, args).unwrap();
            let (updated, stored, present) = written(&fetched);
            assert_eq!(updated, key);
            assert_eq!(present.state, WeightsState::Present);
            assert_eq!(present.checked, ["LICENSE", "local-a.gguf"]);
            let calls = lab.ports.take();
            assert_eq!(calls.len(), want.pin.files.len());
            for ((call, request, bound), file) in calls.iter().zip(&want.pin.files) {
                assert_eq!(*call, PortCall::new(ports::SOURCE, ports::SOURCE_FILE));
                assert!(bound.is_none());
                let request = RequestFrame::read(request).unwrap();
                assert_eq!(request.host, WEIGHTS_SOURCE_HOST);
                assert_eq!(request.method, "GET");
                assert_eq!(request.path, fetch_path(&want.pin, &file.path).unwrap());
            }
            lab.rows.0.insert(updated, stored);
        }
        assert_eq!(fs::read(&cached).unwrap(), bytes);
        assert_eq!(fs::read(dir.join("LICENSE")).unwrap(), licence);

        // No source calls or rewrites on a hit; a same-length corrupt file is not a hit.
        use std::os::unix::fs::MetadataExt;
        for folder in [&cache, &dir] {
            assert_eq!(fs::metadata(folder).unwrap().mode() & 0o777, 0o700);
        }
        let before = fs::metadata(&cached).unwrap();
        assert_eq!(before.mode() & 0o777, 0o600);
        let hit = lab.call(&jobs::FETCH, direct.clone()).unwrap();
        assert_eq!(fs::metadata(&cached).unwrap().ino(), before.ino());
        assert_eq!(written(&hit).2.state, WeightsState::Present);
        assert!(lab.ports.take().is_empty());
        fs::write(&cached, &tampered).unwrap();
        lab.answers.borrow_mut().push_back(http(200, &bytes));
        let repaired = lab.call(&jobs::FETCH, direct).unwrap();
        assert_eq!(written(&repaired).2.state, WeightsState::Present);
        let calls = lab.ports.take();
        assert_eq!(calls.len(), 1);
        let request = RequestFrame::read(&calls[0].1).unwrap();
        assert_eq!(request.path, fetch_path(&want.pin, "local-a.gguf").unwrap());
        assert_eq!(fs::read(&cached).unwrap(), bytes);
        runtime
            .serve_named_model(&model.model, generate_ask(), None)
            .unwrap();
        assert_eq!(runtime.stats().active_workers, 1);
        let loaded = runtime.process();
        let named = WeightsNamed {
            pin_digest: row.pin_digest,
            state: WeightsState::Present,
        };
        let dropped = lab.call(&verbs::DROP, encode(&named)).unwrap();
        assert_eq!(dropped.batch.wants, [Want::Delete(key.clone())]);
        assert_eq!(
            dropped.arms,
            [ArmMove::Disarm {
                job: jobs::FETCH,
                about: key.clone()
            }]
        );
        assert_eq!(runtime.stats().active_workers, 0);
        assert_ne!(runtime.process(), loaded);
        lab.rows.0.remove(&key);

        // A matching digest alone is insufficient: the length must also match the pin.
        want.pin.files[1].bytes += 1;
        lab.answers
            .borrow_mut()
            .extend([card, http(200, licence), http(200, &bytes)]);
        let (key, stored, _) = written(&lab.call(&verbs::WANT, encode(&want)).unwrap());
        lab.rows.0.insert(key.clone(), stored);
        let failed = lab.call(&jobs::FETCH, encode(&key)).unwrap();
        assert_eq!(written(&failed).2.state, mismatch);
    }

    #[test]
    fn release_verification_pins_bytes_once_and_refuses_mismatch_or_bad_features() {
        let dir = tempfile::tempdir().unwrap();
        let exe_bytes = b"fake-neon-binary-bytes-0123456789";
        let (exe, rec) = write_release_pair(dir.path(), exe_bytes, |_| {});
        let verified = VerifiedRuntime::load(&exe, &rec).expect("valid release verifies");
        assert!(verified.build.args.is_empty());
        assert_eq!(verified.build.hash, ContentHash::of(exe_bytes));
        assert_eq!(verified.pins.features, "mini,lean,room-turn");

        // Hash mismatch on disk refuses verification.
        let tampered_dir = tempfile::tempdir().unwrap();
        let (t_exe, t_rec) = write_release_pair(tampered_dir.path(), exe_bytes, |_| {});
        fs::write(&t_exe, b"tampered-bytes").unwrap();
        assert!(VerifiedRuntime::load(&t_exe, &t_rec).is_err());

        // `features` as JSON array (not one string) refuses verification.
        let arr_dir = tempfile::tempdir().unwrap();
        let (a_exe, a_rec) = write_release_pair(arr_dir.path(), exe_bytes, |r| {
            r["features"] = json!(["mini", "lean"]);
        });
        assert!(VerifiedRuntime::load(&a_exe, &a_rec).is_err());

        // Missing executable or release record registers NO `model.slot` port.
        let vault_dir = tempfile::tempdir().unwrap();
        let mut opening =
            Opening::on_this_machine(vault_dir.path().join("data"), vault_dir.path().join("keys"));
        let bad_cfg = LocalModelsConfig {
            runtime_executable: Some(t_exe),
            release_record: Some(t_rec),
            ..Default::default()
        };
        assert!(!install_on_opening(&mut opening, &bad_cfg));
        assert!(!opening.ports.local.contains_key(&MODEL_SLOT));
    }

    #[test]
    fn pool_reuses_persistent_workers_recovers_from_crash_honors_idle_setting_and_revokes() {
        let launcher = Arc::new(MockLauncher::new());
        let grant = Id::of(Purpose::new("test.local_models"), &[b"g1"]);
        let pool = LocalModelPool::with_launcher(
            launcher.clone(),
            test_verified_runtime(),
            grant,
            PoolSettings::default(),
        );

        let bytes_a = sample_gguf(b"model-a");
        let hash_a = BlobHash::of(&bytes_a);
        let bytes_b = sample_gguf(b"model-b");
        let hash_b = BlobHash::of(&bytes_b);
        let ask = |text: &str| TextGenerateAsk {
            text: text.into(),
            temperature: 0.0,
            top_k: None,
            top_p: None,
            max_tokens: 4,
            seed: Some(1),
        };

        // 1. Cold calls for A and B spawn one worker each.
        let out_a1 = pool
            .generate(
                hash_a,
                Box::new({
                    let b = bytes_a.clone();
                    move || Ok(b.clone())
                }),
                ask("a1"),
            )
            .expect("a1");
        let out_b1 = pool
            .generate(
                hash_b,
                Box::new({
                    let b = bytes_b.clone();
                    move || Ok(b.clone())
                }),
                ask("b1"),
            )
            .expect("b1");
        assert_eq!(launcher.spawns.load(Ordering::SeqCst), 2);
        let stats1 = pool.stats();
        assert_eq!(stats1.active_workers, 2);
        let pid_a = stats1.worker_pids[&hash_a].0;
        let pid_b = stats1.worker_pids[&hash_b].0;
        assert_ne!(pid_a, pid_b);
        assert!(out_a1.text.contains(&format!("pid={pid_a}")));
        assert!(out_b1.text.contains(&format!("pid={pid_b}")));

        // 2. Second calls reuse both already-loaded workers (ZERO extra spawns, loader not called).
        let out_a2 = pool
            .generate(
                hash_a,
                Box::new(|| panic!("warm hit must not reload bytes")),
                ask("a2"),
            )
            .expect("a2");
        let out_b2 = pool
            .generate(
                hash_b,
                Box::new(|| panic!("warm hit must not reload bytes")),
                ask("b2"),
            )
            .expect("b2");
        assert_eq!(launcher.spawns.load(Ordering::SeqCst), 2);
        assert!(out_a2.text.contains(&format!("pid={pid_a}")));
        assert!(out_b2.text.contains(&format!("pid={pid_b}")));

        // 3a. Idle crash recovery on A leaves B untouched and transparently restarts A.
        launcher.kill_pid(pid_a);
        let out_a3 = pool
            .generate(
                hash_a,
                Box::new({
                    let b = bytes_a.clone();
                    move || Ok(b.clone())
                }),
                ask("a3"),
            )
            .expect("a3 after idle crash");
        let stats3 = pool.stats();
        let pid_a2 = stats3.worker_pids[&hash_a].0;
        assert_ne!(pid_a2, pid_a);
        assert_eq!(stats3.worker_pids[&hash_b].0, pid_b);
        assert!(out_a3.text.contains(&format!("pid={pid_a2}")));

        // 3b. Mid-call crash recovery on B transparently restarts B and succeeds.
        launcher.arm_mid_call_crash(pid_b);
        let out_b3 = pool
            .generate(
                hash_b,
                Box::new({
                    let b = bytes_b.clone();
                    move || Ok(b.clone())
                }),
                ask("b3"),
            )
            .expect("b3 after mid-call crash");
        let stats4 = pool.stats();
        let pid_b2 = stats4.worker_pids[&hash_b].0;
        assert_ne!(pid_b2, pid_b);
        assert!(out_b3.text.contains(&format!("pid={pid_b2}")));

        // 4. Idle unload timeout Setting: None keeps loaded; Some(short) evicts idle workers.
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(pool.stats().active_workers, 2);
        pool.set_idle_unload_timeout(Some(Duration::from_millis(20)));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(pool.stats().active_workers, 0);
        pool.set_idle_unload_timeout(None);
        pool.generate(
            hash_a,
            Box::new({
                let b = bytes_a.clone();
                move || Ok(b.clone())
            }),
            ask("a4"),
        )
        .expect("a4 restarts cleanly after idle unload");
        assert_eq!(pool.stats().active_workers, 1);

        // 5. Grant revocation passes `host.child_revoked` through cleanly with zero retry.
        assert_eq!(pool.revoke(), 1);
        let err = pool
            .generate(
                hash_a,
                Box::new({
                    let b = bytes_a.clone();
                    move || Ok(b.clone())
                }),
                ask("a5"),
            )
            .expect_err("revoked grant must fail");
        assert!(matches!(err, GenerateError::Revoked(r) if r.word == CHILD_REVOKED));
        launcher.kill_all_workers();
    }

    #[test]
    fn organ_entry_and_local_port_share_pool_and_return_slot_failure_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let file_a = dir.path().join("model-a.gguf");
        let bytes_a = sample_gguf(b"shared-local-model-a");
        fs::write(&file_a, &bytes_a).unwrap();
        let sha_a: [u8; 32] = digest(&SHA256, &bytes_a).as_ref().try_into().unwrap();

        let launcher = Arc::new(MockLauncher::new());
        let grant = Id::of(Purpose::new("test.local_models.shared"), &[b"g2"]);
        let runtime = Arc::new(LocalModelRuntime::with_launcher(
            launcher.clone(),
            test_verified_runtime(),
            grant,
            vec![LocalModelEntry {
                model: "local-a".into(),
                path: file_a.clone(),
                expected_sha256: Some(sha_a),
                expected_bytes: Some(bytes_a.len() as u64),
                kinds: vec![CallKind::Generate],
            }],
            PoolSettings::default(),
        ));
        let body = LocalInferenceBody::new(Some(Arc::clone(&runtime)));
        let cx = ActContext {
            act: Id::of(Purpose::new("test.act"), &[b"1"]),
            actor: core_pack_api::decls::grant::Holder::machine(Id::of(
                Purpose::new("test.m"),
                &[b"1"],
            )),
            for_whom: core_pack_api::decls::grant::Holder::machine(Id::of(
                Purpose::new("test.m"),
                &[b"1"],
            )),
            place: Place::whole_world(Id::of(Purpose::new("test.w"), &[b"1"])),
            at: Moment(1_000),
            settings: BTreeMap::new(),
            scope: ScopeValue::nothing(Id::of(Purpose::new("test.m"), &[b"1"]), Moment(1_000)),
        };

        // 1. Named local model via `local.slot.serve` loads worker once.
        let req = slot_request();
        let input = ActInput {
            args: postcard::to_allocvec(&req).unwrap(),
            ..ActInput::default()
        }
        .encode();
        let ans = body
            .call(&verbs::SLOT_SERVE, &cx, &EmptyView, &input, &NoCore)
            .expect("serve succeeds");
        let decoded: SlotAnswer = postcard::from_bytes(&ans.output).unwrap();
        assert!(matches!(decoded, SlotAnswer::Served { .. }));
        assert_eq!(launcher.spawns.load(Ordering::SeqCst), 1);

        // 2. `model.slot.continue` with same file bytes reuses that exact loaded worker!
        let cont = ContinuationRequest {
            hash: BlobHash::of(&bytes_a),
            size: bytes_a.len() as u64,
            bytes: bytes_a.clone(),
            text: "continue".into(),
            temperature: 0.0,
            top_k: 0,
            top_p: 1.0,
            max_output_tokens: 4,
            seed: 7,
            n: 2,
        };
        let cont_raw = runtime
            .call(
                &Name::new("model.slot.continue"),
                &postcard::to_allocvec(&cont).unwrap(),
            )
            .expect("continue succeeds");
        let cont_reply: ContinuationReply = postcard::from_bytes(&cont_raw).unwrap();
        assert_eq!(cont_reply.branches.len(), 2);
        assert_eq!(cont_reply.branches[0].seed, 7);
        assert_eq!(cont_reply.branches[1].seed, 8);
        assert_eq!(cont_reply.branches[0].finish, BranchFinish::Length);
        assert_eq!(launcher.spawns.load(Ordering::SeqCst), 1);

        // 3. Missing model file returns structured `slot_failure.rs` failure (`NotSent`, `local.not_ready`).
        fs::remove_file(&file_a).unwrap();
        let missing_ans = body
            .call(&verbs::SLOT_SERVE, &cx, &EmptyView, &input, &NoCore)
            .expect("missing model answers structured SlotAnswer::Failed");
        let missing: SlotAnswer = postcard::from_bytes(&missing_ans.output).unwrap();
        assert!(matches!(
            missing,
            SlotAnswer::Failed(f) if f.class == FailureClass::NotSent && f.detail == "local.not_ready"
        ));
    }
}
