//! Release verification and local model file catalog for the host `model.slot` runtime.
//!
//! Portable across operating systems: verifies the native runtime executable once at configure
//! against its release record's SHA-256 and five runtime pins, and resolves named local model
//! files with digest and GGUF v3 header checks.

use crate::child::PinnedBuild;
use crate::child::native::NativePins;
use core_base::hex;
use core_pack_api::ContentHash;
use core_rows::store::BlobHash;
use pack_local_inference::forms::WeightsState;
use pack_local_inference::forms::slot::{CallKind, SlotDescribed};
use pack_local_inference::this_machine::{self, OrganProcess};
use pack_local_inference::weights_pin::{is_sha256_hex, sha256_bytes};
use ring::digest::{SHA256, digest};
use serde_json::Value as JsonValue;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// GGUF v3 file prefix (complete little-endian revision, matching `vault_bytes::decode_request`).
pub const GGUF_V3_MAGIC: &[u8; 8] = b"GGUF\x03\x00\x00\x00";

/// Five runtime identity pins verified from the approved release record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimePins {
    pub runtime: String,
    pub features: String,
    pub backend: String,
    pub library_version: String,
    pub kernel_sha256: String,
}

/// Verified native runtime build pinned once at host configure time.
///
/// Can only be constructed by [`VerifiedRuntime::load`] after SHA-256 and release-pin verification
/// succeeds, guaranteeing empty `args`, string `features`, and `ContentHash::of` the verified bytes.
#[derive(Clone, Debug)]
pub struct VerifiedRuntime {
    pub build: PinnedBuild,
    pub pins: RuntimePins,
}

impl VerifiedRuntime {
    /// Verifies `executable` ONCE against `release_record`'s SHA-256, optional byte length, and
    /// five runtime pins (`runtime`, `features` as one string, `backend`, `library_version`,
    /// `kernel_sha256`).
    pub fn load(executable: &Path, release_record: &Path) -> Result<Self, String> {
        let record_bytes = fs::read(release_record).map_err(|err| {
            format!(
                "cannot read release record {}: {err}",
                release_record.display()
            )
        })?;
        let record: JsonValue = serde_json::from_slice(&record_bytes)
            .map_err(|err| format!("release record is not valid JSON: {err}"))?;
        if !record.is_object() {
            return Err("release record must be a JSON object".into());
        }

        let expected_sha256 = required_string(&record, "sha256")?;
        if !is_sha256_hex(&expected_sha256) {
            return Err("release record sha256 must be 64 lowercase hex digits".into());
        }

        let runtime = required_known_string(&record, "runtime")?;
        let features = required_known_string(&record, "features")?;
        let backend = required_string(&record, "backend")?;
        if !matches!(backend.as_str(), "cpu" | "cuda" | "metal") {
            return Err(format!(
                "release record backend must be cpu, cuda or metal, got {backend:?}"
            ));
        }
        let library_version = required_known_string(&record, "library_version")?;
        let kernel_sha256 = required_known_string(&record, "kernel_sha256")?;
        if !is_sha256_hex(&kernel_sha256) {
            return Err("release record kernel_sha256 must be 64 lowercase hex digits".into());
        }

        let canon_exe = fs::canonicalize(executable).map_err(|err| {
            format!(
                "cannot locate runtime executable {}: {err}",
                executable.display()
            )
        })?;
        let meta = fs::metadata(&canon_exe).map_err(|err| {
            format!(
                "cannot stat runtime executable {}: {err}",
                canon_exe.display()
            )
        })?;
        if !meta.is_file() {
            return Err(format!(
                "runtime executable {} is not a regular file",
                canon_exe.display()
            ));
        }

        let exe_bytes = fs::read(&canon_exe).map_err(|err| {
            format!(
                "cannot read runtime executable {}: {err}",
                canon_exe.display()
            )
        })?;
        if let Some(expected_len) = record.get("bytes") {
            let Some(expected_len) = expected_len.as_u64() else {
                return Err("release record bytes must be an unsigned integer".into());
            };
            if exe_bytes.len() as u64 != expected_len {
                return Err(format!(
                    "runtime executable length {} does not match release record bytes {}",
                    exe_bytes.len(),
                    expected_len
                ));
            }
        }

        let actual_sha256 = hex::encode(digest(&SHA256, &exe_bytes).as_ref());
        if actual_sha256 != expected_sha256 {
            return Err(format!(
                "runtime executable sha256 mismatch: expected {expected_sha256}, got {actual_sha256}"
            ));
        }

        let build = PinnedBuild {
            hash: ContentHash::of(&exe_bytes),
            program: canon_exe,
            args: Vec::new(),
        };
        let pins = RuntimePins {
            runtime,
            features,
            backend,
            library_version,
            kernel_sha256,
        };
        Ok(Self { build, pins })
    }

    /// Constructs the verified runtime explicitly for in-memory unit tests without a real binary.
    #[cfg(test)]
    pub(crate) fn for_test(build: PinnedBuild, pins: RuntimePins) -> Self {
        Self { build, pins }
    }

    /// Lease policy follows the release pin, never a request or a worker's self-report.
    pub(super) fn needs_cuda_lease(&self) -> bool {
        self.pins.backend == "cuda"
    }

    /// Builds the complete 8-key launch pins for a single verified model file digest.
    pub fn pins_for_model(&self, model_hash: BlobHash) -> NativePins {
        let model_pin = format!("blake3:{}", model_hash.to_hex());
        NativePins {
            model: model_pin.clone(),
            tokenizer: model_pin,
            template: "none".into(),
            runtime: self.pins.runtime.clone(),
            features: self.pins.features.clone(),
            backend: self.pins.backend.clone(),
            library_version: self.pins.library_version.clone(),
            kernel_sha256: self.pins.kernel_sha256.clone(),
        }
    }
}

fn required_string(record: &JsonValue, key: &str) -> Result<String, String> {
    record
        .get(key)
        .and_then(JsonValue::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("release record missing string field {key}"))
}

fn required_known_string(record: &JsonValue, key: &str) -> Result<String, String> {
    let value = required_string(record, key)?;
    if matches!(value.trim(), "" | "unknown") {
        return Err(format!(
            "release record field {key} must be known and non-empty"
        ));
    }
    Ok(value)
}

/// One local model file registered on this machine for `model.slot.serve`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalModelEntry {
    pub model: String,
    pub path: PathBuf,
    pub expected_sha256: Option<[u8; 32]>,
    pub expected_bytes: Option<u64>,
    pub kinds: Vec<CallKind>,
}

/// Parses `<model>=<path>` or `<model>=<path>:<64-lowercase-hex-sha256>`.
pub fn parse_model_spec(spec: &str) -> Result<LocalModelEntry, String> {
    let Some((model, rest)) = spec.split_once('=') else {
        return Err(format!(
            "local model spec must be <model>=<path>[:<sha256>]: {spec}"
        ));
    };
    let model = model.trim();
    if model.is_empty() || rest.is_empty() {
        return Err(format!("local model spec has empty model or path: {spec}"));
    }
    let (path_str, expected_sha256) = match rest.rsplit_once(':') {
        Some((head, tail)) if !head.is_empty() && !Path::new(rest).exists() => {
            let Some(bytes) = sha256_bytes(tail) else {
                return Err(format!(
                    "local model spec pin must be 64 lowercase hex sha256 digits: {tail}"
                ));
            };
            (head, Some(bytes))
        }
        _ => (rest, None),
    };
    Ok(LocalModelEntry {
        model: model.to_string(),
        path: PathBuf::from(path_str),
        expected_sha256,
        expected_bytes: None,
        kinds: vec![CallKind::Generate],
    })
}

/// Configuration for the host's local model runtime.
#[derive(Clone, Debug)]
pub struct LocalModelsConfig {
    pub runtime_executable: Option<PathBuf>,
    pub release_record: Option<PathBuf>,
    pub models: Vec<LocalModelEntry>,
    /// Vault-private directory for fetched pins. No destination means no fetch.
    pub weights_cache: Option<PathBuf>,
    pub run_root: Option<PathBuf>,
    /// Host scheduler for CUDA launches, installed with the measured local scope.
    pub gpu_leases: Option<Arc<dyn super::pool::GpuLeases>>,
    /// Idle unload timeout from Setting; `None` = models stay loaded indefinitely.
    pub idle_unload_timeout: Option<Duration>,
    pub pages: u32,
    pub step_timeout: Duration,
    pub memory_bytes: u64,
}

impl Default for LocalModelsConfig {
    fn default() -> Self {
        Self {
            runtime_executable: None,
            release_record: None,
            models: Vec::new(),
            weights_cache: None,
            run_root: None,
            gpu_leases: None,
            idle_unload_timeout: None,
            pages: 2,
            step_timeout: Duration::from_secs(60),
            memory_bytes: 4 << 30,
        }
    }
}

/// Why a named local model file could not be resolved on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelLookupError {
    /// Model name is not registered or its file is missing on disk.
    Missing { evicted: Option<BlobHash> },
    /// Model file failed GGUF header, length, or pinned SHA-256 verification.
    HashMismatch { evicted: Option<BlobHash> },
}

/// Verified identity and location of a named local model file ready to serve.
#[derive(Clone, Debug)]
pub struct ResolvedModel {
    pub hash: BlobHash,
    pub path: PathBuf,
    pub expected_sha256: Option<[u8; 32]>,
    pub expected_bytes: Option<u64>,
    pub preloaded_bytes: Option<Vec<u8>>,
}

#[derive(Clone, Debug)]
struct CachedFile {
    hash: BlobHash,
    len: u64,
    modified: Option<SystemTime>,
}

struct CatalogSlot {
    entry: LocalModelEntry,
    cached: Option<CachedFile>,
}

/// Host-side registry of local model files available on this machine.
pub struct LocalModelCatalog {
    entries: Mutex<BTreeMap<String, CatalogSlot>>,
}

impl LocalModelCatalog {
    pub fn new(entries: Vec<LocalModelEntry>) -> Self {
        let map = entries
            .into_iter()
            .map(|entry| {
                (
                    entry.model.clone(),
                    CatalogSlot {
                        entry,
                        cached: None,
                    },
                )
            })
            .collect();
        Self {
            entries: Mutex::new(map),
        }
    }

    /// Describes all registered local models according to current disk presence and process state.
    pub fn describe(&self, process: OrganProcess) -> SlotDescribed {
        let guard = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let lines = guard
            .values()
            .map(|slot| {
                let state = if is_regular_file(&slot.entry.path) {
                    WeightsState::Present
                } else {
                    WeightsState::Wanted
                };
                this_machine::model_here(
                    &slot.entry.model,
                    &state,
                    process,
                    slot.entry.kinds.clone(),
                )
            })
            .collect();
        this_machine::described(lines)
    }

    /// Forget the loaded file's identity without removing the configured path or reading it again.
    pub(super) fn evict(&self, model: &str) -> Option<BlobHash> {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.get_mut(model)?.cached.take().map(|file| file.hash)
    }

    /// Resolves `model` to its verified `BlobHash`, avoiding redundant file reads on warm hits
    /// while detecting file removal or modification immediately.
    pub fn resolve(&self, model: &str) -> Result<ResolvedModel, ModelLookupError> {
        self.resolve_with_previous(model)
            .map(|(resolved, _)| resolved)
    }

    /// A valid replacement must retire the old worker too, not just a missing or invalid file.
    pub(super) fn resolve_with_previous(
        &self,
        model: &str,
    ) -> Result<(ResolvedModel, Option<BlobHash>), ModelLookupError> {
        let mut guard = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(slot) = guard.get_mut(model) else {
            return Err(ModelLookupError::Missing { evicted: None });
        };
        let meta = match fs::metadata(&slot.entry.path) {
            Ok(meta) if meta.is_file() => meta,
            _ => {
                let evicted = slot.cached.take().map(|c| c.hash);
                return Err(ModelLookupError::Missing { evicted });
            }
        };
        let len = meta.len();
        let modified = meta.modified().ok();
        if let Some(cached) = &slot.cached
            && cached.len == len
            && cached.modified == modified
        {
            return Ok((
                ResolvedModel {
                    hash: cached.hash,
                    path: slot.entry.path.clone(),
                    expected_sha256: slot.entry.expected_sha256,
                    expected_bytes: slot.entry.expected_bytes,
                    preloaded_bytes: None,
                },
                None,
            ));
        }

        let evicted = slot.cached.take().map(|c| c.hash);
        let bytes = read_and_verify_model_file(
            &slot.entry.path,
            slot.entry.expected_sha256,
            slot.entry.expected_bytes,
        )
        .map_err(|err| match err {
            ModelLookupError::Missing { .. } => ModelLookupError::Missing { evicted },
            ModelLookupError::HashMismatch { .. } => ModelLookupError::HashMismatch { evicted },
        })?;
        let hash = BlobHash::of(&bytes);
        slot.cached = Some(CachedFile {
            hash,
            len: bytes.len() as u64,
            modified,
        });
        let resolved = ResolvedModel {
            hash,
            path: slot.entry.path.clone(),
            expected_sha256: slot.entry.expected_sha256,
            expected_bytes: slot.entry.expected_bytes,
            preloaded_bytes: Some(bytes),
        };
        Ok((resolved, evicted.filter(|old| *old != hash)))
    }
}

/// Reads a model file from disk and verifies GGUF v3 header plus optional length and SHA-256 pins.
pub fn read_and_verify_model_file(
    path: &Path,
    expected_sha256: Option<[u8; 32]>,
    expected_bytes: Option<u64>,
) -> Result<Vec<u8>, ModelLookupError> {
    let meta = match fs::metadata(path) {
        Ok(meta) if meta.is_file() => meta,
        _ => return Err(ModelLookupError::Missing { evicted: None }),
    };
    if let Some(expected_len) = expected_bytes
        && meta.len() != expected_len
    {
        return Err(ModelLookupError::HashMismatch { evicted: None });
    }
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(ModelLookupError::Missing { evicted: None });
        }
        Err(_) => return Err(ModelLookupError::Missing { evicted: None }),
    };
    if bytes.is_empty() || !bytes.starts_with(GGUF_V3_MAGIC) {
        return Err(ModelLookupError::HashMismatch { evicted: None });
    }
    if let Some(expected_len) = expected_bytes
        && bytes.len() as u64 != expected_len
    {
        return Err(ModelLookupError::HashMismatch { evicted: None });
    }
    if let Some(expected) = expected_sha256
        && digest(&SHA256, &bytes).as_ref() != expected
    {
        return Err(ModelLookupError::HashMismatch { evicted: None });
    }
    Ok(bytes)
}

fn is_regular_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file())
}
