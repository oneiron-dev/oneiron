// SPDX-License-Identifier: Apache-2.0
//! Recipe G: fd 0 is a launcher-owned, immutable GGUF, not a model path.
//! Darwin builds try the native device for `auto` and `metal`. Under `auto` a
//! device that fails its checks leaves the model on the exact CPU path and the
//! reason in `execution`; under `metal` the load is refused with the reason.
use crate::{
    backend::{greedy, DecodeBackend, Pick},
    execution::{choose, refuse_before_load, BackendRefusal, Choice, Execution, MetalOutcome, RequestedBackend},
    prompt::Prompt, sha256, snapshot::Tensor, Result,
};
use neon_decode_qwen35_gguf as gg;
use std::{fs::File, os::fd::AsRawFd, ptr::NonNull};

struct Mapping {
    ptr: NonNull<u8>,
    len: usize,
}

// SAFETY: PROT_READ, immutable backing file by launch contract. Only Drop
// unmaps, after borrowed slices and the device have gone away.
unsafe impl Send for Mapping {}
unsafe impl Sync for Mapping {}

impl Mapping {
    fn open(file: File) -> Result<Self> {
        let fd = file.as_raw_fd();
        let meta = file.metadata().map_err(|_| "model fstat")?;
        // SAFETY: fd is live; F_GETFL does not take a third argument.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if !meta.is_file() || flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY {
            return Err("model must be a regular read-only file".into());
        }
        #[cfg(target_os = "linux")]
        {
            let seals = unsafe { libc::fcntl(fd, libc::F_GET_SEALS) };
            let required = libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK;
            if seals >= 0 && seals & required != required { return Err("unsealed model".into()); }
        }
        let len = usize::try_from(meta.len()).map_err(|_| "model length")?;
        if len < 24 || len > isize::MAX as usize { return Err("model length".into()); }
        // SAFETY: the file stays mapped after close. The launcher must not
        // truncate or modify its contents during the worker's lifetime.
        let raw = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ,
                                      libc::MAP_PRIVATE, fd, 0) };
        if raw == libc::MAP_FAILED { return Err("model mmap".into()); }
        Ok(Self { ptr: NonNull::new(raw.cast()).ok_or("null mapping")?, len })
    }
    fn data(&self) -> &[u8] {
        // SAFETY: offset zero and length from fstat; borrow bounded by self.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}
impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: this is the sole owner of the original mapping.
        unsafe { libc::munmap(self.ptr.as_ptr().cast(), self.len); }
    }
}

pub struct Qwen35 {
    #[cfg(target_os = "macos")]
    device: Option<gg::metal::Device<'static>>,
    /// Absent when a native device runs the model. An unusable tensor is
    /// reported by the first call that needs it, as before.
    plan: Option<gg::Result<gg::CpuPlan>>,
    model: gg::Model,
    mapping: Mapping,
    digest: String,
    stops: Vec<u32>,
    /// The `packed_bytes_at_most` limit the model was loaded with.
    packed_bytes_limit: usize,
    /// Bytes a full panel copy of the weights needs on the CPU path, whether
    /// or not one is held (on Metal: what the CPU path would need); `0` when
    /// no CPU plan can be built for the file.
    packed_bytes_needed: usize,
    /// Why `auto` runs on the CPU: the failure of the Metal device it tried.
    /// `None` when nothing was tried or nothing failed.
    fallback_reason: Option<String>,
}

/// Why [`Qwen35::try_load_with_options`] loaded nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum LoadError {
    /// The backend request: `unsupported_backend` with its reason, or `invalid_request`.
    Backend(BackendRefusal),
    /// The file is not a usable Qwen3.5 GGUF (mapping, parse, tokenizer or template).
    Model(String),
}

impl From<LoadError> for String {
    /// The error string of [`Qwen35::load_with_options`], as before: the wire
    /// code of a backend refusal, otherwise the model error.
    fn from(error: LoadError) -> Self {
        match error {
            LoadError::Backend(refusal) => refusal.code().to_owned(),
            LoadError::Model(message) => message,
        }
    }
}

/// The native device: Metal on macOS. Elsewhere a type without values, as no
/// device can be made there.
#[cfg(target_os = "macos")]
type NativeDevice = gg::metal::Device<'static>;
#[cfg(not(target_os = "macos"))]
type NativeDevice = std::convert::Infallible;

/// One attempt to make the Metal device over `data`. The device's own
/// capability, pipeline and startup parity checks all report through `Err`.
///
/// # Safety
/// `data` must stay mapped, unmodified and at the same address until the
/// returned device is dropped.
unsafe fn metal_device(model: &gg::Model, data: &[u8]) -> MetalOutcome<NativeDevice> {
    #[cfg(test)]
    if let Some(reason) = crate::execution::test_hook::injected_metal_failure() {
        return MetalOutcome::Failed(reason);
    }
    #[cfg(target_os = "macos")]
    {
        // SAFETY: the caller's contract above.
        match unsafe { gg::metal::Device::new_unchecked(model, data) } {
            Ok(device) => MetalOutcome::Ready(device),
            Err(reason) => MetalOutcome::Failed(reason),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (model, data);
        MetalOutcome::NotCompiled(crate::execution::METAL_NOT_COMPILED)
    }
}

/// The `execution` object of a model on a Metal device.
#[cfg(target_os = "macos")]
fn metal_execution(device: &gg::metal::Device<'_>, packed_bytes_needed: usize, packed_bytes_limit: usize) -> Execution {
    let info = device.info();
    let check = device.startup_check();
    Execution::Metal {
        packed_bytes_needed: packed_bytes_needed as u64,
        packed_bytes_limit: packed_bytes_limit as u64,
        device: info.name.clone(),
        apple_family: info.apple_family,
        startup_check: crate::execution::StartupCheckReport {
            passed: check.passed,
            contract: check.contract.to_owned(),
            max_abs_diff: check.max_abs_diff,
            max_scaled_diff: check.max_scaled_diff,
            bound: check.bound,
            max_scaled_diff_quantised_batch: check.max_scaled_diff_quantised_batch,
            bound_quantised_batch: check.bound_quantised_batch,
        },
    }
}

/// Helpers for the unit tests of this crate that load a Qwen3.5 file.
#[cfg(test)]
pub(crate) mod test_support {
    /// `bytes` as a sealed, read-only model descriptor, as a launcher passes one.
    pub(crate) fn model_file(bytes: &[u8]) -> std::fs::File {
        use std::{os::unix::fs::DirBuilderExt, sync::atomic::{AtomicUsize, Ordering}};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "nd-unit-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let file = crate::transport::readonly_region(&dir, bytes).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        file
    }
}

/// The tiny Qwen3.5 GGUF of the component crate's tests.
#[cfg(test)]
#[path = "../crates/neon-decode-qwen35-gguf/tests/support/tiny.rs"]
#[allow(dead_code)]
pub(crate) mod tiny;

#[derive(Clone, Default)]
pub struct Cache {
    #[cfg(target_os = "macos")]
    metal: gg::metal::MetalCache,
    cpu: gg::CpuCache,
    logits: Vec<f32>,
    position: usize,
}

impl Qwen35 {
    /// The prompt and device use the same file. No out-of-band tokenizer,
    /// template override, inferred model name or cached identity is trusted.
    pub fn load(file: File) -> Result<(Self, Prompt)> {
        Self::load_with_options(file, "auto", gg::PACKED_BYTES_AT_MOST)
    }

    pub fn load_with_backend(file: File, backend: &str) -> Result<(Self, Prompt)> {
        Self::load_with_options(file, backend, gg::PACKED_BYTES_AT_MOST)
    }

    pub fn load_with_options(
        file: File,
        backend: &str,
        packed_bytes_at_most: usize,
    ) -> Result<(Self, Prompt)> {
        Self::try_load_with_options(file, backend, packed_bytes_at_most).map_err(String::from)
    }

    /// [`Self::load_with_options`] with the refusal kept apart from a bad
    /// file, and the reason of a backend refusal kept for the wire `detail`.
    pub fn try_load_with_options(
        file: File,
        backend: &str,
        packed_bytes_at_most: usize,
    ) -> std::result::Result<(Self, Prompt), LoadError> {
        // A request this build can never run (a name that is not a backend,
        // `cuda`, `metal` without Metal) is refused before the file is mapped
        // and hashed.
        let requested = RequestedBackend::parse(backend).map_err(LoadError::Backend)?;
        refuse_before_load(requested).map_err(LoadError::Backend)?;
        let mapping = Mapping::open(file).map_err(LoadError::Model)?;
        let data = mapping.data();
        let mut model = gg::Model::parse(data).map_err(LoadError::Model)?;
        let prompt = Prompt::gguf(&model, data).map_err(LoadError::Model)?;
        let mut stops = Vec::new();
        for (i, text) in model.tokens.iter().enumerate() {
            if Some(i as u32) == model.eos || matches!(text.as_str(), "<|endoftext|>" |
                "<|im_end|>" | "<|fim_pad|>" | "<|repo_name|>" | "<|file_sep|>") {
                stops.push(i as u32);
            }
        }
        let digest = format!("sha256:{}", sha256(data));
        // SAFETY: mapping is owned by the returned object and its address is
        // stable across moves. Fields drop in declaration order: device before
        // mmap; on an early return the device, declared later, drops first.
        let choice = choose(requested, || unsafe { metal_device(&model, data) })
            .map_err(LoadError::Backend)?;
        #[cfg(target_os = "macos")]
        let (device, fallback_reason) = match choice {
            Choice::Metal(device) => (Some(device), None),
            Choice::Cpu { fallback_reason } => (None, fallback_reason),
        };
        #[cfg(not(target_os = "macos"))]
        let fallback_reason = match choice {
            Choice::Metal(never) => match never {},
            Choice::Cpu { fallback_reason } => fallback_reason,
        };
        #[cfg(target_os = "macos")]
        let native = device.is_some();
        #[cfg(not(target_os = "macos"))]
        let native = false;
        let plan = (!native)
            .then(|| gg::CpuPlan::with_packed_bytes_at_most(&model, data, packed_bytes_at_most));
        let packed_bytes_needed = match &plan {
            Some(plan) => plan.as_ref().map_or(0, gg::CpuPlan::packed_bytes_needed),
            // What the CPU path would need: a plan with packing off resolves
            // the tensors and allocates no panel.
            None => gg::CpuPlan::with_packed_bytes_at_most(&model, data, 0)
                .map_or(0, |unpacked| unpacked.packed_bytes_needed()),
        };
        // Lean owns the two maps used on calls. Release the large input tables.
        model.tokens = Vec::new();
        model.merges = Vec::new();
        model.token_types = Vec::new();
        Ok((Self {
            #[cfg(target_os = "macos")]
            device,
            plan, model, mapping, digest, stops,
            packed_bytes_limit: packed_bytes_at_most,
            packed_bytes_needed,
            fallback_reason,
        }, prompt))
    }
    fn cpu_forward(&self, cache: &mut gg::CpuCache, ids: &[u32]) -> Result<Vec<f32>> {
        let plan = self.plan.as_ref().ok_or("no CPU plan")?.as_ref().map_err(String::clone)?;
        plan.forward(self.mapping.data(), cache, ids)
    }
    pub fn stop_ids(&self) -> &[u32] { &self.stops }
    pub fn hparams(&self) -> &gg::Hp { &self.model.hp }
    pub fn packed_bytes(&self) -> usize {
        self.plan
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map_or(0, gg::CpuPlan::packed_bytes)
    }
    /// Bytes a full panel copy of the weights needs on the CPU path (on Metal:
    /// what the CPU path would need); `0` when no CPU plan can be built.
    pub fn packed_bytes_needed(&self) -> usize { self.packed_bytes_needed }
    /// True when the CPU path holds its panel copy (`packed_bytes() > 0`).
    pub fn cpu_packed(&self) -> bool { self.packed_bytes() > 0 }
    /// The `packed_bytes_at_most` limit the model was loaded with.
    pub fn packed_bytes_limit(&self) -> usize { self.packed_bytes_limit }
    /// Why `auto` runs this model on the CPU, if a Metal device failed.
    pub fn fallback_reason(&self) -> Option<&str> { self.fallback_reason.as_deref() }
    /// How this model runs; [`DecodeBackend::execution`] is its JSON form.
    pub fn execution_report(&self) -> Execution {
        #[cfg(target_os = "macos")]
        if let Some(device) = &self.device {
            return metal_execution(device, self.packed_bytes_needed, self.packed_bytes_limit);
        }
        Execution::Cpu {
            packed_bytes: self.packed_bytes() as u64,
            packed_bytes_needed: self.packed_bytes_needed as u64,
            packed_bytes_limit: self.packed_bytes_limit as u64,
            fallback_reason: self.fallback_reason.clone(),
        }
    }
    pub fn resident_bytes(&self) -> u64 {
        #[cfg(target_os = "macos")]
        if let Some(dev) = &self.device {
            return dev.bytes();
        }
        self.mapping.len as u64
    }
}

impl DecodeBackend for Qwen35 {
    type Cache = Cache;
    fn model_id(&self) -> &str { "qwen35" }
    fn model_digest(&self) -> String { self.digest.clone() }
    fn backend(&self) -> &'static str {
        #[cfg(target_os = "macos")]
        { if self.device.is_some() { "metal" } else { "cpu" } }
        #[cfg(not(target_os = "macos"))]
        { "cpu" }
    }
    fn library_version(&self) -> &'static str { crate::identity::QWEN35_VERSION }
    fn kernel_sha256(&self, executable: &str) -> Result<String> {
        #[cfg(target_os = "macos")]
        if self.device.is_some() {
            return Ok(sha256(gg::metal::library()));
        }
        Ok(executable.to_owned())
    }
    // Snapshot v1 stores only the canonical session IDs. The opaque, device-
    // dependent recurrent and KV state is reconstructed deterministically.
    fn state_bytes_per_token(&self) -> usize { 0 }
    fn state_kinds(&self) -> &'static [&'static str] { &["tokens-replay"] }
    fn tensors(&self, _: &Cache) -> Vec<Tensor> { Vec::new() }
    fn restore(&self, ids: &[u32], tensors: &[Tensor]) -> Result<Cache> {
        if !tensors.is_empty() { return Err("unexpected Qwen snapshot tensors".into()); }
        let mut cache = Cache::default();
        self.ingest(&mut cache, ids)?;
        Ok(cache)
    }
    fn gpu_bytes(&self) -> u64 {
        #[cfg(target_os = "macos")]
        if let Some(dev) = &self.device {
            return dev.bytes();
        }
        0
    }
    fn vocab_size(&self) -> usize { self.model.hp.vocab }
    fn context_limit(&self) -> usize { self.model.hp.context.min(8192) }
    fn ingest(&self, cache: &mut Cache, ids: &[u32]) -> Result<()> {
        if ids.is_empty() { return Ok(()); }
        let end = cache.position.checked_add(ids.len()).ok_or("position overflow")?;
        if end > self.model.hp.context.min(8192) || ids.iter().any(|&x| x as usize >= self.model.hp.vocab) {
            return Err("qwen35 token or context out of range".into());
        }
        #[cfg(target_os = "macos")]
        let logits = if let Some(dev) = &self.device {
            gg::metal::forward(dev, &mut cache.metal, ids)?
        } else {
            self.cpu_forward(&mut cache.cpu, ids)?
        };
        #[cfg(not(target_os = "macos"))]
        let logits = self.cpu_forward(&mut cache.cpu, ids)?;
        if logits.len() != self.model.hp.vocab { return Err("wrong logits shape".into()); }
        cache.logits = logits;
        cache.position = end;
        Ok(())
    }
    fn logits(&self, cache: &Cache, _: usize) -> Result<Vec<f32>> {
        if cache.logits.is_empty() { return Err("empty context".into()); }
        Ok(cache.logits.clone())
    }
    fn pick(&self, cache: &Cache, _: usize) -> Result<Pick> { greedy(&cache.logits) }
    fn is_stop(&self, id: u32) -> bool { self.stops.contains(&id) }
    // The GGUF pipeline always uses Prompt's stateful byte decoder.
    fn piece(&self, _: u32) -> (&'static str, String) { ("content", String::new()) }
    fn execution(&self) -> serde_json::Value { self.execution_report().to_json() }
}

#[cfg(test)]
mod tests {
    use super::{test_support::model_file, tiny, LoadError, Qwen35};
    use crate::execution::test_hook::InjectedMetalFailure;
    use crate::{backend::DecodeBackend, execution::{BackendRefusal, Execution}};
    use neon_decode_qwen35_gguf as gg;

    const CAPABILITY: &str = "the GPU is not MTLGPUFamilyApple7 or newer";
    const PARITY: &str = "startup parity check failed: max scaled diff 0.31 exceeds the bound 0.02";

    fn load(data: &[u8], backend: &str, limit: usize) -> Result<Qwen35, LoadError> {
        Qwen35::try_load_with_options(model_file(data), backend, limit).map(|(model, _)| model)
    }

    #[test]
    fn injected_failure_is_per_thread_and_restored() {
        let data = tiny::tiny();
        {
            let _outer = InjectedMetalFailure::new(CAPABILITY);
            {
                let _inner = InjectedMetalFailure::new(PARITY);
                let fallen = load(&data, "auto", gg::PACKED_BYTES_AT_MOST).unwrap();
                assert_eq!(fallen.fallback_reason(), Some(PARITY));
                assert_eq!(fallen.backend(), "cpu");
                let refused = load(&data, "metal", gg::PACKED_BYTES_AT_MOST).err().unwrap();
                assert_eq!(refused, LoadError::Backend(BackendRefusal::Unsupported(PARITY.to_owned())));
                // The string form keeps the code callers matched on before.
                assert_eq!(String::from(refused), "unsupported_backend");
                // `cpu` never attempts Metal, so it never names a reason.
                assert_eq!(load(&data, "cpu", gg::PACKED_BYTES_AT_MOST).unwrap().fallback_reason(), None);
                // Another thread sees no hook.
                let elsewhere = std::thread::spawn({
                    let data = data.clone();
                    move || load(&data, "auto", gg::PACKED_BYTES_AT_MOST).unwrap().fallback_reason().map(str::to_owned)
                }).join().unwrap();
                assert_ne!(elsewhere.as_deref(), Some(PARITY));
                assert_ne!(elsewhere.as_deref(), Some(CAPABILITY));
            }
            assert_eq!(load(&data, "auto", gg::PACKED_BYTES_AT_MOST).unwrap().fallback_reason(), Some(CAPABILITY));
        }
        #[cfg(not(target_os = "macos"))]
        {
            // Nothing attempted, nothing fell back; `metal` names why not, and
            // before the file is read: an unusable file gets the same answer.
            let not_compiled = LoadError::Backend(BackendRefusal::Unsupported(
                crate::execution::METAL_NOT_COMPILED.to_owned()));
            assert_eq!(load(&data, "auto", gg::PACKED_BYTES_AT_MOST).unwrap().fallback_reason(), None);
            assert_eq!(load(&data, "metal", 0).err().unwrap(), not_compiled);
            assert_eq!(load(&data[..data.len() / 2], "metal", 0).err().unwrap(), not_compiled);
            assert_eq!(load(&data[..24], "metal", 0).err().unwrap(), not_compiled);
            assert!(matches!(load(&data[..data.len() / 2], "auto", 0), Err(LoadError::Model(_))));
        }
        assert_eq!(load(&data, "cuda", 0).err().unwrap(), LoadError::Backend(BackendRefusal::Unsupported(
            crate::execution::CUDA_UNSUPPORTED.to_owned())));
        assert_eq!(load(&data, "gpu", 0).err().unwrap(), LoadError::Backend(BackendRefusal::InvalidName));
        assert!(matches!(load(&data[..data.len() / 2], "cpu", 0), Err(LoadError::Model(_))));
    }

    #[test]
    fn execution_report_of_the_packed_and_unpacked_cpu_paths() {
        let data = tiny::tiny();
        let packed = load(&data, "cpu", gg::PACKED_BYTES_AT_MOST).unwrap();
        let needed = packed.packed_bytes_needed();
        assert!(needed > 0 && packed.cpu_packed());
        assert_eq!(packed.execution_report(), Execution::Cpu {
            packed_bytes: needed as u64, packed_bytes_needed: needed as u64,
            packed_bytes_limit: gg::PACKED_BYTES_AT_MOST as u64, fallback_reason: None,
        });
        for limit in [needed - 1, 0] {
            let unpacked = load(&data, "cpu", limit).unwrap();
            assert!(!unpacked.cpu_packed());
            assert_eq!((unpacked.packed_bytes(), unpacked.packed_bytes_limit()), (0, limit));
            assert_eq!(unpacked.packed_bytes_needed(), needed);
            assert_eq!(unpacked.execution()["cpu_packed"], false);
        }
        let exact = load(&data, "cpu", needed).unwrap();
        assert_eq!(exact.packed_bytes(), needed);
        assert_eq!(exact.execution()["cpu_packed"], true);
    }
}
