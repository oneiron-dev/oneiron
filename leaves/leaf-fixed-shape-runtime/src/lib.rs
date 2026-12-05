//! Fixed-shape model runtime for Apple Neural Engine direct execution, Core ML, and
//! caller-provided native fallbacks.
//!
//! # Backends
//!
//! [`probe_model`] tries three backends in order:
//! 1. [`BackendKind::AneDirect`] (feature `ane-direct`, off by default; macOS aarch64 only):
//!    compiles and runs the `.mlmodelc` package's `model.mil` and `weights/weight.bin` directly
//!    through private `AppleNeuralEngine.framework` classes (`_ANEInMemoryModel`, `_ANERequest`).
//! 2. [`BackendKind::CoreMl`] (macOS aarch64): loads one `MLModel` per function with compute
//!    units CPU + Neural Engine.
//! 3. [`BackendKind::Native`]: any caller-supplied [`FixedShapeRuntime`] boxed trait object
//!    (such as Oneiron's Candle runtime).
//!
//! # Threading
//!
//! [`FixedShapeRuntime`] is neither `Send` nor `Sync`: a single thread owns the runtime and all
//! Apple Neural Engine / Core ML objects stay on the thread that opened them.

pub mod ane;
pub mod coreml;
pub mod error;
pub mod mil;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod objc_util;
pub mod probe;
pub mod types;

#[cfg(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64"))]
pub use ane::AneDirectRuntime;
pub use ane::{
    AneDirectConfig, AneModelAttributes, AnePortSpec, AneProcedureSpec, CompileBudget,
    DEFAULT_ANE_QOS, DEFAULT_MAX_COMPILES_PER_PROCESS, SurfaceLayout, parse_ane_attributes,
    process_compile_count,
};
pub use coreml::CoreMlConfig;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub use coreml::CoreMlRuntime;
pub use error::{Error, ErrorCode, ProbeError};
pub use mil::{MilFunction, MilRewriteResult, parse_mil_function_names, rewrite_mil_for_ane};
pub use probe::{
    BackendCandidate, FunctionProbe, NativeFallback, ProbeAttempt, ProbeOptions, ProbeOutcome,
    ProbeReport, ProbedRuntime, ReferenceCheck, TensorDiff, Tolerance, channel_argmax_agreement,
    compare_tensors, probe_candidates, probe_model,
};
pub use types::{
    BackendKind, DType, FunctionSpec, LoadReport, TensorBuf, TensorMut, TensorSpec, TensorView,
    validate_inputs, validate_outputs,
};

/// Single-threaded runtime interface implemented by every fixed-shape backend.
///
/// Implementations are intentionally `!Sync` (and Apple framework backends are also `!Send`):
/// one owning thread opens and calls a runtime.
pub trait FixedShapeRuntime {
    /// Which backend is backing this runtime.
    fn backend(&self) -> BackendKind;

    /// Compile/load timing and cache report recorded when the runtime was opened.
    fn load_report(&self) -> LoadReport;

    /// Functions exposed by this model, with their declared inputs, outputs, element types,
    /// and fixed shapes.
    fn functions(&self) -> &[FunctionSpec];

    /// Runs `function` synchronously with dense row-major host buffers.
    ///
    /// Every declared input of `function` must be present in `inputs` with matching dtype and
    /// element count. `outputs` names the declared outputs to copy out (any subset or all of
    /// them, in any order).
    fn run(
        &mut self,
        function: &str,
        inputs: &[(&str, TensorView<'_>)],
        outputs: &mut [(&str, TensorMut<'_>)],
    ) -> Result<(), Error>;
}
