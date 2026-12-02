//! Backend probing, fallback ordering, output verification, and tensor comparison metrics.
//!
//! [`probe_model`] tries backends in fixed priority order:
//! 1. [`BackendKind::AneDirect`] (when built on macOS aarch64 with `--features ane-direct`)
//! 2. [`BackendKind::CoreMl`] (on macOS aarch64)
//! 3. [`BackendKind::Native`] (caller-supplied fallback, for example Candle)
//!
//! Any error, Objective-C exception, Rust panic, non-finite output, or reference mismatch
//! records a failed row in [`ProbeReport`] and falls back to the next candidate. The probe
//! never panics.

use std::any::Any;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::FixedShapeRuntime;
use crate::ane::AneDirectConfig;
use crate::coreml::CoreMlConfig;
use crate::error::{Error, ErrorCode, ProbeError};
use crate::types::{BackendKind, FunctionSpec, LoadReport, TensorBuf, TensorMut, TensorView};

/// Element-wise numerical tolerance for reference output checks during probing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    /// Minimum required cosine similarity (`cosine >= min_cosine`).
    pub min_cosine: f64,
    /// Maximum allowed element-wise absolute difference (`max_abs <= max_abs`).
    pub max_abs: f64,
}

/// Reference outputs and acceptance tolerance for one function's probe run.
#[derive(Clone, Debug)]
pub struct ReferenceCheck {
    pub outputs: Vec<(String, TensorBuf)>,
    pub tolerance: Tolerance,
}

/// Optional per-function probe input and reference check.
#[derive(Clone, Debug, Default)]
pub struct FunctionProbe {
    /// Named dense inputs to feed during probing. When `None`, zero-filled buffers of the
    /// function's declared shapes and dtypes are fed.
    pub inputs: Option<Vec<(String, TensorBuf)>>,
    /// Optional reference outputs and tolerance. Even when `None`, all outputs are checked
    /// for finiteness.
    pub reference: Option<ReferenceCheck>,
}

/// Caller-provided native fallback runtime (e.g. Candle).
pub enum NativeFallback {
    /// An already-constructed runtime implementing [`FixedShapeRuntime`].
    Ready(Box<dyn FixedShapeRuntime>),
    /// A lazy constructor invoked only if all higher-priority backends fail.
    Lazy(Box<dyn FnOnce() -> Result<Box<dyn FixedShapeRuntime>, Error>>),
}

/// Options controlling [`probe_model`].
#[derive(Default)]
pub struct ProbeOptions {
    /// Settings for the direct ANE backend (QoS, process compile cap).
    pub ane_direct: AneDirectConfig,
    /// Settings for the Core ML backend (optional explicit function list).
    pub coreml: CoreMlConfig,
    /// Optional per-function probe inputs and reference checks keyed by function name.
    pub probes: BTreeMap<String, FunctionProbe>,
    /// Optional caller-provided fallback runtime tried after `AneDirect` and `CoreMl`.
    pub native: Option<NativeFallback>,
}

impl ProbeOptions {
    /// Attaches an already-constructed native fallback runtime as the last backend.
    pub fn with_native(mut self, runtime: Box<dyn FixedShapeRuntime>) -> Self {
        self.native = Some(NativeFallback::Ready(runtime));
        self
    }

    /// Attaches a lazy native fallback constructor invoked only if earlier backends fail.
    pub fn with_native_loader(
        mut self,
        loader: impl FnOnce() -> Result<Box<dyn FixedShapeRuntime>, Error> + 'static,
    ) -> Self {
        self.native = Some(NativeFallback::Lazy(Box::new(loader)));
        self
    }

    /// Registers a probe specification for function `name`.
    pub fn with_function_probe(mut self, name: impl Into<String>, probe: FunctionProbe) -> Self {
        self.probes.insert(name.into(), probe);
        self
    }
}

/// Outcome of one backend candidate in a [`ProbeReport`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// The backend opened, passed all probe runs and checks, and was selected.
    Selected,
    /// The backend failed to open or failed verification.
    Failed {
        /// Stable fixed error code.
        error: ErrorCode,
        /// Human-readable detail.
        detail: String,
    },
}

/// One row of [`ProbeReport`], corresponding to one backend tried.
#[derive(Clone, Debug)]
pub struct ProbeAttempt {
    pub backend: BackendKind,
    pub outcome: ProbeOutcome,
    /// Load report returned by the backend if opening succeeded.
    pub load_report: Option<LoadReport>,
    /// Wall-clock milliseconds spent opening the backend.
    pub open_ms: f64,
    /// Wall-clock milliseconds spent running and checking probe functions (`0.0` if open failed).
    pub probe_ms: f64,
}

/// Full report of every backend tried by the probe, in order.
#[derive(Clone, Debug)]
pub struct ProbeReport {
    pub attempts: Vec<ProbeAttempt>,
}

/// Successful probe output: the selected runtime plus the full per-backend report.
pub struct ProbedRuntime {
    pub runtime: Box<dyn FixedShapeRuntime>,
    pub report: ProbeReport,
}

/// One candidate backend supplied to [`probe_candidates`].
pub struct BackendCandidate {
    pub kind: BackendKind,
    pub open: Box<dyn FnOnce() -> Result<Box<dyn FixedShapeRuntime>, Error>>,
}

impl BackendCandidate {
    /// Constructs a candidate backend from its kind and opener closure.
    pub fn new(
        kind: BackendKind,
        open: impl FnOnce() -> Result<Box<dyn FixedShapeRuntime>, Error> + 'static,
    ) -> Self {
        Self {
            kind,
            open: Box::new(open),
        }
    }
}

/// Element-wise comparison summary between two tensor buffers of equal length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TensorDiff {
    pub max_abs: f64,
    pub cosine: f64,
}

/// Opens the first working backend for `model_dir` in priority order:
/// `AneDirect` -> `CoreMl` -> caller `Native` fallback.
///
/// Never panics: panics inside any backend or native callback are caught and recorded as
/// [`ErrorCode::Panic`].
pub fn probe_model(model_dir: &Path, options: ProbeOptions) -> Result<ProbedRuntime, ProbeError> {
    let ProbeOptions {
        ane_direct,
        coreml,
        probes,
        native,
    } = options;

    let dir_ane: PathBuf = model_dir.to_path_buf();
    let dir_cml: PathBuf = model_dir.to_path_buf();

    let mut candidates = vec![
        BackendCandidate::new(BackendKind::AneDirect, move || {
            open_ane_direct(&dir_ane, &ane_direct)
        }),
        BackendCandidate::new(BackendKind::CoreMl, move || open_coreml(&dir_cml, &coreml)),
    ];

    if let Some(fallback) = native {
        match fallback {
            NativeFallback::Ready(rt) => {
                candidates.push(BackendCandidate::new(BackendKind::Native, move || Ok(rt)));
            }
            NativeFallback::Lazy(loader) => {
                candidates.push(BackendCandidate {
                    kind: BackendKind::Native,
                    open: loader,
                });
            }
        }
    }

    probe_candidates(candidates, &probes)
}

/// Probes an ordered list of candidate backends, selecting the first one that opens, runs
/// every declared function with finite outputs, and satisfies all caller reference checks.
///
/// Useful both internally for [`probe_model`] and for portable tests with fake backends.
/// Never panics.
pub fn probe_candidates(
    candidates: Vec<BackendCandidate>,
    probes: &BTreeMap<String, FunctionProbe>,
) -> Result<ProbedRuntime, ProbeError> {
    let mut attempts = Vec::with_capacity(candidates.len());

    for candidate in candidates {
        let kind = candidate.kind;
        let t_open = Instant::now();
        let open_res = catch_backend_panic(candidate.open);
        let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;

        let mut runtime = match open_res {
            Ok(rt) => rt,
            Err(err) => {
                attempts.push(ProbeAttempt {
                    backend: kind,
                    outcome: ProbeOutcome::Failed {
                        error: err.code(),
                        detail: err.detail().to_owned(),
                    },
                    load_report: None,
                    open_ms,
                    probe_ms: 0.0,
                });
                continue;
            }
        };

        let load_report = match catch_backend_panic(|| Ok(runtime.load_report())) {
            Ok(report) => Some(report),
            Err(err) => {
                let _ = catch_unwind(AssertUnwindSafe(move || drop(runtime)));
                attempts.push(ProbeAttempt {
                    backend: kind,
                    outcome: ProbeOutcome::Failed {
                        error: err.code(),
                        detail: err.detail().to_owned(),
                    },
                    load_report: None,
                    open_ms,
                    probe_ms: 0.0,
                });
                continue;
            }
        };

        let t_probe = Instant::now();
        let probe_res = catch_backend_panic(|| verify_runtime(&mut *runtime, probes));
        let probe_ms = t_probe.elapsed().as_secs_f64() * 1000.0;

        match probe_res {
            Ok(()) => {
                attempts.push(ProbeAttempt {
                    backend: kind,
                    outcome: ProbeOutcome::Selected,
                    load_report,
                    open_ms,
                    probe_ms,
                });
                return Ok(ProbedRuntime {
                    runtime,
                    report: ProbeReport { attempts },
                });
            }
            Err(err) => {
                // Drop the failing runtime inside catch_unwind so a panicking Drop cannot escape.
                let _ = catch_unwind(AssertUnwindSafe(move || drop(runtime)));
                attempts.push(ProbeAttempt {
                    backend: kind,
                    outcome: ProbeOutcome::Failed {
                        error: err.code(),
                        detail: err.detail().to_owned(),
                    },
                    load_report,
                    open_ms,
                    probe_ms,
                });
            }
        }
    }

    Err(ProbeError {
        report: ProbeReport { attempts },
    })
}

/// Computes `max_abs` and cosine similarity between two equal-length tensor buffers.
pub fn compare_tensors(a: &TensorBuf, b: &TensorBuf) -> Result<TensorDiff, Error> {
    if a.len() != b.len() {
        return Err(Error::new(
            ErrorCode::ReferenceMismatch,
            format!("tensor length mismatch: {} vs {}", a.len(), b.len()),
        ));
    }
    let va = a.to_f64_vec();
    let vb = b.to_f64_vec();

    let mut max_abs = 0.0_f64;
    let mut dot = 0.0_f64;
    let mut norm_a_sq = 0.0_f64;
    let mut norm_b_sq = 0.0_f64;
    for (&x, &y) in va.iter().zip(&vb) {
        if !x.is_finite() || !y.is_finite() {
            return Err(Error::new(
                ErrorCode::NonFiniteOutput,
                "non-finite value encountered during tensor comparison",
            ));
        }
        let diff = (x - y).abs();
        if diff > max_abs {
            max_abs = diff;
        }
        dot += x * y;
        norm_a_sq += x * x;
        norm_b_sq += y * y;
    }

    let cosine = if norm_a_sq == 0.0 && norm_b_sq == 0.0 {
        1.0
    } else if norm_a_sq == 0.0 || norm_b_sq == 0.0 {
        0.0
    } else {
        (dot / (norm_a_sq.sqrt() * norm_b_sq.sqrt())).clamp(-1.0, 1.0)
    };

    Ok(TensorDiff { max_abs, cosine })
}

/// Computes `(agreeing_positions, total_positions)` for argmax over the channel axis.
///
/// For rank >= 2 (e.g. `[1, 53, 1, L]` or `[1, 13, 768]`), the channel axis is axis 1;
/// for rank 1 (`[C]`), it is axis 0.
pub fn channel_argmax_agreement(
    a: &TensorBuf,
    b: &TensorBuf,
    shape: &[usize],
) -> Result<(usize, usize), Error> {
    if shape.is_empty() || shape.contains(&0) {
        return Err(Error::new(
            ErrorCode::InvalidOutput,
            format!("invalid shape {shape:?} for argmax agreement"),
        ));
    }
    let total_elems: usize = shape
        .iter()
        .try_fold(1usize, |acc, &d| acc.checked_mul(d))
        .ok_or_else(|| {
            Error::new(
                ErrorCode::InvalidOutput,
                format!("shape {shape:?} overflows element count"),
            )
        })?;
    if a.len() != total_elems || b.len() != total_elems {
        return Err(Error::new(
            ErrorCode::InvalidOutput,
            format!(
                "buffer lengths ({}, {}) do not match shape {shape:?} ({total_elems} elems)",
                a.len(),
                b.len()
            ),
        ));
    }

    let (outer, channels, inner) = if shape.len() == 1 {
        (1usize, shape[0], 1usize)
    } else {
        let outer = shape[0];
        let channels = shape[1];
        let inner = shape[2..].iter().product::<usize>();
        (outer, channels, inner)
    };

    let va = a.to_f64_vec();
    let vb = b.to_f64_vec();
    let mut same = 0usize;
    let total = outer * inner;

    for o in 0..outer {
        let base_o = o * channels * inner;
        for i in 0..inner {
            let mut best_a = 0usize;
            let mut best_a_val = va[base_o + i];
            let mut best_b = 0usize;
            let mut best_b_val = vb[base_o + i];
            for c in 1..channels {
                let idx = base_o + c * inner + i;
                let xa = va[idx];
                let xb = vb[idx];
                if xa > best_a_val {
                    best_a_val = xa;
                    best_a = c;
                }
                if xb > best_b_val {
                    best_b_val = xb;
                    best_b = c;
                }
            }
            if best_a == best_b {
                same += 1;
            }
        }
    }

    Ok((same, total))
}

fn verify_runtime(
    runtime: &mut dyn FixedShapeRuntime,
    probes: &BTreeMap<String, FunctionProbe>,
) -> Result<(), Error> {
    let functions: Vec<FunctionSpec> = runtime.functions().to_vec();
    if functions.is_empty() {
        return Err(Error::new(
            ErrorCode::UnsupportedLayout,
            "runtime exposes no functions",
        ));
    }

    // Reject caller probe entries referencing functions the backend does not expose.
    for probe_fn in probes.keys() {
        if !functions.iter().any(|f| &f.name == probe_fn) {
            return Err(Error::new(
                ErrorCode::UnknownFunction,
                format!("probe function {probe_fn:?} not offered by backend"),
            ));
        }
    }

    for func in &functions {
        let spec_probe = probes.get(&func.name);

        let owned_inputs: Vec<(String, TensorBuf)> = match spec_probe.and_then(|p| p.inputs.as_ref())
        {
            Some(provided) => provided.clone(),
            None => {
                let mut zeros = Vec::with_capacity(func.inputs.len());
                for in_spec in &func.inputs {
                    zeros.push((in_spec.name.clone(), TensorBuf::zeros(in_spec)?));
                }
                zeros
            }
        };

        let mut owned_outputs: Vec<(String, TensorBuf)> = Vec::with_capacity(func.outputs.len());
        for out_spec in &func.outputs {
            owned_outputs.push((out_spec.name.clone(), TensorBuf::zeros(out_spec)?));
        }

        let in_views: Vec<(&str, TensorView<'_>)> = owned_inputs
            .iter()
            .map(|(name, buf)| (name.as_str(), buf.as_view()))
            .collect();
        {
            let mut out_muts: Vec<(&str, TensorMut<'_>)> = owned_outputs
                .iter_mut()
                .map(|(name, buf)| (name.as_str(), buf.as_mut()))
                .collect();
            runtime.run(&func.name, &in_views, &mut out_muts)?;
        }

        for (out_name, out_buf) in &owned_outputs {
            if !out_buf.all_finite() {
                return Err(Error::new(
                    ErrorCode::NonFiniteOutput,
                    format!(
                        "probe output {out_name:?} of function {:?} contains NaN or infinity",
                        func.name
                    ),
                ));
            }
        }

        if let Some(ref_check) = spec_probe.and_then(|p| p.reference.as_ref()) {
            let tol = ref_check.tolerance;
            for (ref_name, ref_buf) in &ref_check.outputs {
                let Some((_, got_buf)) = owned_outputs.iter().find(|(n, _)| n == ref_name) else {
                    return Err(Error::new(
                        ErrorCode::InvalidOutput,
                        format!(
                            "reference output {ref_name:?} not produced by function {:?}",
                            func.name
                        ),
                    ));
                };
                let diff = compare_tensors(got_buf, ref_buf)?;
                if !diff.cosine.is_finite()
                    || diff.cosine < tol.min_cosine
                    || diff.max_abs > tol.max_abs
                {
                    return Err(Error::new(
                        ErrorCode::ReferenceMismatch,
                        format!(
                            "function {:?} output {ref_name:?} failed reference check: cosine={:.6} (min {:.6}), max_abs={:.6} (max {:.6})",
                            func.name, diff.cosine, tol.min_cosine, diff.max_abs, tol.max_abs
                        ),
                    ));
                }
            }
        }
    }

    Ok(())
}

fn catch_backend_panic<T>(f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(res) => res,
        Err(payload) => Err(Error::new(ErrorCode::Panic, panic_payload_message(payload))),
    }
}

fn panic_payload_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(msg) = payload.downcast_ref::<&str>() {
        (*msg).to_owned()
    } else if let Some(msg) = payload.downcast_ref::<String>() {
        msg.clone()
    } else {
        "backend panicked with non-string payload".to_owned()
    }
}

#[cfg(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64"))]
fn open_ane_direct(
    model_dir: &Path,
    config: &AneDirectConfig,
) -> Result<Box<dyn FixedShapeRuntime>, Error> {
    let rt = crate::ane::AneDirectRuntime::open(model_dir, config)?;
    Ok(Box::new(rt))
}

#[cfg(all(not(feature = "ane-direct"), target_os = "macos", target_arch = "aarch64"))]
fn open_ane_direct(
    _model_dir: &Path,
    _config: &AneDirectConfig,
) -> Result<Box<dyn FixedShapeRuntime>, Error> {
    Err(Error::new(
        ErrorCode::FeatureDisabled,
        "cargo feature `ane-direct` is disabled",
    ))
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn open_ane_direct(
    _model_dir: &Path,
    _config: &AneDirectConfig,
) -> Result<Box<dyn FixedShapeRuntime>, Error> {
    Err(Error::new(
        ErrorCode::UnsupportedPlatform,
        "AneDirect backend requires macOS aarch64",
    ))
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn open_coreml(
    model_dir: &Path,
    config: &CoreMlConfig,
) -> Result<Box<dyn FixedShapeRuntime>, Error> {
    let rt = crate::coreml::CoreMlRuntime::open(model_dir, config)?;
    Ok(Box::new(rt))
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn open_coreml(
    _model_dir: &Path,
    _config: &CoreMlConfig,
) -> Result<Box<dyn FixedShapeRuntime>, Error> {
    Err(Error::new(
        ErrorCode::UnsupportedPlatform,
        "CoreMl backend requires macOS aarch64",
    ))
}
