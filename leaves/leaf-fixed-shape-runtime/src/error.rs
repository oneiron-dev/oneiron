//! Structured errors with fixed, machine-readable codes.

use std::fmt;

use crate::probe::ProbeReport;

/// Fixed error name reported by runtime operations and probe rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// A backend was disabled at compile time (for example, `ane-direct` feature off).
    FeatureDisabled,
    /// A backend is not available on the current OS or CPU architecture.
    UnsupportedPlatform,
    /// Filesystem or model package read error.
    Io,
    /// `dlopen` of AppleNeuralEngine.framework failed.
    FrameworkUnavailable,
    /// A required private Objective-C class or selector is missing.
    PrivateClassMissing,
    /// The MIL program has an `int32` input that is not exclusively cast to const `"fp16"`.
    UnsupportedInt32Input,
    /// The MIL program could not be parsed.
    MilParse,
    /// The per-process ANE compile cap was reached.
    CompileLimitReached,
    /// Creating `_ANEInMemoryModelDescriptor` or `_ANEInMemoryModel` failed.
    DescriptorFailed,
    /// Compiling the model for the Neural Engine failed.
    CompileFailed,
    /// Loading the compiled model failed.
    LoadFailed,
    /// Reading or parsing loaded model attributes failed.
    AttributeParse,
    /// A port's layout is not handled (`Depth != 1`, `Interleave != 1`, unknown dtype, bad strides, or shape mismatch).
    UnsupportedLayout,
    /// Allocating or locking an IOSurface failed.
    SurfaceAllocation,
    /// Building `_ANERequest` or Core ML feature provider failed.
    RequestFailed,
    /// An Objective-C exception was thrown and caught.
    ObjcException,
    /// Evaluating a function failed.
    EvaluateFailed,
    /// The requested function name does not exist in this runtime.
    UnknownFunction,
    /// Caller input buffers did not match the function's declared inputs.
    InvalidInput,
    /// Caller output buffers did not match the function's declared outputs.
    InvalidOutput,
    /// A probe output contained NaN or infinity.
    NonFiniteOutput,
    /// A probe output differed from the caller's reference beyond tolerance.
    ReferenceMismatch,
    /// No backend in the probe succeeded.
    NoBackendAvailable,
    /// A backend panicked during probe execution.
    Panic,
}

impl ErrorCode {
    /// Stable snake_case identifier for logs, metrics, and probe reports.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FeatureDisabled => "feature_disabled",
            Self::UnsupportedPlatform => "unsupported_platform",
            Self::Io => "io_error",
            Self::FrameworkUnavailable => "framework_unavailable",
            Self::PrivateClassMissing => "private_class_missing",
            Self::UnsupportedInt32Input => "unsupported_int32_input",
            Self::MilParse => "mil_parse_error",
            Self::CompileLimitReached => "compile_limit_reached",
            Self::DescriptorFailed => "descriptor_failed",
            Self::CompileFailed => "compile_failed",
            Self::LoadFailed => "load_failed",
            Self::AttributeParse => "attribute_parse_error",
            Self::UnsupportedLayout => "unsupported_layout",
            Self::SurfaceAllocation => "surface_allocation_failed",
            Self::RequestFailed => "request_failed",
            Self::ObjcException => "objc_exception",
            Self::EvaluateFailed => "evaluate_failed",
            Self::UnknownFunction => "unknown_function",
            Self::InvalidInput => "invalid_input",
            Self::InvalidOutput => "invalid_output",
            Self::NonFiniteOutput => "non_finite_output",
            Self::ReferenceMismatch => "reference_mismatch",
            Self::NoBackendAvailable => "no_backend_available",
            Self::Panic => "panic",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Error returned by fixed-shape runtime operations.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {detail}")]
pub struct Error {
    code: ErrorCode,
    detail: String,
}

impl Error {
    /// Creates an error with a fixed code and human-readable detail.
    pub fn new(code: ErrorCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    /// The fixed error code.
    pub const fn code(&self) -> ErrorCode {
        self.code
    }

    /// Human-readable error detail.
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

/// Error returned when every backend tried by the probe failed.
#[derive(Clone, Debug, thiserror::Error)]
#[error("no fixed-shape runtime backend succeeded ({} attempted)", report.attempts.len())]
pub struct ProbeError {
    /// Per-backend report of every failed attempt.
    pub report: ProbeReport,
}
