// SPDX-License-Identifier: Apache-2.0
//! How a loaded model runs, reported beside its identity pins and never part
//! of them: the backend taken, whether the CPU path holds its packed panel
//! copy of the weights, and why `backend: "auto"` fell back to the CPU.
//!
//! Also the backend choice of a load, portable so that every row is tested
//! on every target (the Metal attempt is a closure the caller supplies):
//!
//! | requested | Metal device made       | Metal device failed (reason)      | Metal not in this build      |
//! |-----------|-------------------------|-----------------------------------|------------------------------|
//! | `auto`    | Metal                   | CPU, `fallback_reason` = reason   | CPU, no `fallback_reason`    |
//! | `metal`   | Metal                   | `unsupported_backend`, the reason | `unsupported_backend`, why * |
//! | `cpu`     | CPU, not attempted      | CPU, not attempted                | CPU, not attempted           |
//! | `cuda`    | `unsupported_backend` * | `unsupported_backend` *           | `unsupported_backend` *      |
//! | other     | `invalid_request` *     | `invalid_request` *               | `invalid_request` *          |
//!
//! The cells marked * are refused before a model file is mapped, hashed or
//! even looked at: `cuda` and other names by [`RequestedBackend::parse`], and
//! `metal` on a build without Metal (a compile-time fact) by
//! [`refuse_before_load`]. [`choose`] still answers every row, so its table
//! stays total and tested; on a build without Metal its `NotCompiled` row is
//! reached only for `auto`.
use serde_json::{json, Value};

/// The reason a `cuda` request is refused.
pub const CUDA_UNSUPPORTED: &str = "this worker has no CUDA backend";
/// The reason a `metal` request is refused by a build without Metal.
pub const METAL_NOT_COMPILED: &str = "this worker was built without Metal: Metal runs only in macOS builds";
/// The reason a `metal` request for a keepsake (`text_json`) model is refused.
pub const KEEPSAKE_CPU_ONLY: &str = "keepsake models run on the exact CPU path only";

/// A backend a load may ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestedBackend {
    /// Metal where it is built and its device passes its checks, else the exact CPU path.
    Auto,
    /// The exact CPU path; Metal is never attempted.
    Cpu,
    /// Metal or a refusal.
    Metal,
}

/// Why a load refuses its backend request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendRefusal {
    /// `unsupported_backend`: the sentence says why, fit to show to a person.
    Unsupported(String),
    /// `invalid_request`: not a backend name.
    InvalidName,
}

impl BackendRefusal {
    /// The wire code the host matches on.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unsupported(_) => "unsupported_backend",
            Self::InvalidName => "invalid_request",
        }
    }

    /// The reason carried as `detail`, when there is one.
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Unsupported(reason) => Some(reason),
            Self::InvalidName => None,
        }
    }
}

impl RequestedBackend {
    /// `auto`, `cpu` or `metal`. `cuda` is refused with its reason; any other
    /// name is not a request.
    pub fn parse(name: &str) -> Result<Self, BackendRefusal> {
        match name {
            "auto" => Ok(Self::Auto),
            "cpu" => Ok(Self::Cpu),
            "metal" => Ok(Self::Metal),
            "cuda" => Err(BackendRefusal::Unsupported(CUDA_UNSUPPORTED.to_owned())),
            _ => Err(BackendRefusal::InvalidName),
        }
    }
}

/// Refuse, before any model file is read, a request this build can never
/// run: `metal` on a build without Metal (Metal is built for macOS targets
/// only). `cuda` and names that are not backends never get here: `parse`
/// refuses them. Both load paths call this between `parse` and the file.
pub fn refuse_before_load(requested: RequestedBackend) -> Result<(), BackendRefusal> {
    // A test that injects a Metal failure needs it to reach `choose`.
    #[cfg(test)]
    if test_hook::injected_metal_failure().is_some() {
        return Ok(());
    }
    if requested == RequestedBackend::Metal && !cfg!(target_os = "macos") {
        return Err(BackendRefusal::Unsupported(METAL_NOT_COMPILED.to_owned()));
    }
    Ok(())
}

/// A failure hook for the Metal attempt of a load, so that the fallback and
/// refusal paths run on targets without Metal. It exists only in `cfg(test)`
/// builds and is per thread, so tests that run in parallel do not see each
/// other's. While a failure is injected, [`refuse_before_load`] lets `metal`
/// through, so the injected sentence is what `choose` answers.
#[cfg(test)]
pub(crate) mod test_hook {
    use std::cell::RefCell;

    thread_local! {
        static INJECTED: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    /// While alive, every Metal attempt of a load on this thread fails with
    /// the given reason. Dropping it restores the previous state.
    pub(crate) struct InjectedMetalFailure {
        previous: Option<String>,
    }

    impl InjectedMetalFailure {
        pub(crate) fn new(reason: &str) -> Self {
            Self { previous: INJECTED.with(|slot| slot.replace(Some(reason.to_owned()))) }
        }
    }

    impl Drop for InjectedMetalFailure {
        fn drop(&mut self) {
            let previous = self.previous.take();
            INJECTED.with(|slot| *slot.borrow_mut() = previous);
        }
    }

    pub(crate) fn injected_metal_failure() -> Option<String> {
        INJECTED.with(|slot| slot.borrow().clone())
    }
}

/// The result of one attempt to make a Metal device.
#[derive(Debug, PartialEq, Eq)]
pub enum MetalOutcome<D> {
    /// The device passed its capability, pipeline and startup parity checks.
    Ready(D),
    /// The device failed one of those checks; the sentence says which.
    Failed(String),
    /// This build has no Metal, so nothing was attempted; the sentence says so.
    NotCompiled(&'static str),
}

/// The backend a load runs on.
#[derive(Debug, PartialEq, Eq)]
pub enum Choice<D> {
    Metal(D),
    /// The exact CPU path. `fallback_reason` is the failure of a Metal device
    /// that `auto` attempted, `None` when nothing was attempted or failed.
    Cpu { fallback_reason: Option<String> },
}

/// Choose the backend for `requested`, calling `metal` at most once and only
/// for `auto` and `metal` (see the module table).
pub fn choose<D>(
    requested: RequestedBackend,
    metal: impl FnOnce() -> MetalOutcome<D>,
) -> Result<Choice<D>, BackendRefusal> {
    match requested {
        RequestedBackend::Cpu => Ok(Choice::Cpu { fallback_reason: None }),
        RequestedBackend::Auto => Ok(match metal() {
            MetalOutcome::Ready(device) => Choice::Metal(device),
            MetalOutcome::Failed(reason) => Choice::Cpu { fallback_reason: Some(reason) },
            MetalOutcome::NotCompiled(_) => Choice::Cpu { fallback_reason: None },
        }),
        RequestedBackend::Metal => match metal() {
            MetalOutcome::Ready(device) => Ok(Choice::Metal(device)),
            MetalOutcome::Failed(reason) => Err(BackendRefusal::Unsupported(reason)),
            MetalOutcome::NotCompiled(reason) => Err(BackendRefusal::Unsupported(reason.to_owned())),
        },
    }
}

/// The startup parity check that admitted a Metal device, as reported.
#[derive(Clone, Debug, PartialEq)]
pub struct StartupCheckReport {
    pub passed: bool,
    pub contract: String,
    /// Largest `|metal - cpu|` over every compared logit.
    pub max_abs_diff: f64,
    /// Largest `|metal - cpu| / (1 + |cpu|)` over every comparison except the
    /// quantised mixture's batch path: the quantity held to `bound` (0.02).
    pub max_scaled_diff: f64,
    pub bound: f64,
    /// The same quantity over the quantised mixture's batch path, held to
    /// `bound_quantised_batch` (0.05).
    pub max_scaled_diff_quantised_batch: f64,
    pub bound_quantised_batch: f64,
}

/// How one loaded model runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Execution {
    /// A model with a single execution path: no packed form and no device
    /// choice (a keepsake model on the exact CPU path, the reference stub).
    Fixed { backend: &'static str },
    /// The exact CPU path of a Qwen3.5 model. Packed when `packed_bytes > 0`;
    /// unpacked (several times slower, the same bits) when `packed_bytes == 0`.
    Cpu {
        packed_bytes: u64,
        packed_bytes_needed: u64,
        packed_bytes_limit: u64,
        fallback_reason: Option<String>,
    },
    /// A Qwen3.5 model on a Metal device. `packed_bytes_needed` is what the
    /// CPU path would need for the same model.
    Metal {
        packed_bytes_needed: u64,
        packed_bytes_limit: u64,
        device: String,
        /// `N` of `MTLGPUFamilyAppleN`; `0` when the device reports none.
        apple_family: u32,
        startup_check: StartupCheckReport,
    },
}

impl Execution {
    /// The `execution` object of `model.load`, `model.list` and `observe --execution`.
    pub fn to_json(&self) -> Value {
        match self {
            Self::Fixed { backend } => json!({"backend": backend, "fallback_reason": null}),
            Self::Cpu { packed_bytes, packed_bytes_needed, packed_bytes_limit, fallback_reason } => json!({
                "backend": "cpu",
                "cpu_packed": *packed_bytes > 0,
                "packed_bytes": packed_bytes,
                "packed_bytes_needed": packed_bytes_needed,
                "packed_bytes_limit": packed_bytes_limit,
                "fallback_reason": fallback_reason,
            }),
            Self::Metal { packed_bytes_needed, packed_bytes_limit, device, apple_family, startup_check } => json!({
                "backend": "metal",
                "packed_bytes": 0,
                "packed_bytes_needed": packed_bytes_needed,
                "packed_bytes_limit": packed_bytes_limit,
                "fallback_reason": null,
                "metal_device": device,
                "metal_family": (*apple_family > 0).then(|| format!("apple{apple_family}")),
                "startup_check": {
                    "passed": startup_check.passed,
                    "contract": startup_check.contract,
                    "max_abs_diff": startup_check.max_abs_diff,
                    "max_scaled_diff": startup_check.max_scaled_diff,
                    "bound": startup_check.bound,
                    "max_scaled_diff_quantised_batch": startup_check.max_scaled_diff_quantised_batch,
                    "bound_quantised_batch": startup_check.bound_quantised_batch,
                },
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Three failures a Metal device can report, each a different sentence.
    const CAPABILITY: &str = "the GPU is not MTLGPUFamilyApple7 or newer";
    const PIPELINE: &str = "pipeline q35_fa_tile needs 256 threads a threadgroup, the device allows 128";
    const PARITY: &str = "startup parity check failed: max scaled diff 0.31 exceeds the bound 0.02";

    /// `choose` with a mocked attempt; also returns how often it was called.
    fn run(requested: &str, outcome: MetalOutcome<&'static str>) -> (Result<Choice<&'static str>, BackendRefusal>, u32) {
        let calls = Cell::new(0);
        let result = RequestedBackend::parse(requested).and_then(|r| {
            choose(r, || {
                calls.set(calls.get() + 1);
                outcome
            })
        });
        (result, calls.get())
    }

    #[test]
    fn every_row_of_the_backend_table() {
        let ready = || MetalOutcome::Ready("device");
        let absent = || MetalOutcome::NotCompiled(METAL_NOT_COMPILED);

        assert_eq!(run("auto", ready()), (Ok(Choice::Metal("device")), 1));
        assert_eq!(run("metal", ready()), (Ok(Choice::Metal("device")), 1));
        for reason in [CAPABILITY, PIPELINE, PARITY] {
            let failed = || MetalOutcome::Failed(reason.to_owned());
            assert_eq!(run("auto", failed()), (Ok(Choice::Cpu { fallback_reason: Some(reason.to_owned()) }), 1));
            assert_eq!(run("metal", failed()), (Err(BackendRefusal::Unsupported(reason.to_owned())), 1));
            assert_eq!(run("cpu", failed()), (Ok(Choice::Cpu { fallback_reason: None }), 0));
        }
        assert_eq!(run("auto", absent()), (Ok(Choice::Cpu { fallback_reason: None }), 1));
        assert_eq!(run("metal", absent()), (Err(BackendRefusal::Unsupported(METAL_NOT_COMPILED.to_owned())), 1));
        assert_eq!(run("cpu", ready()), (Ok(Choice::Cpu { fallback_reason: None }), 0));
        assert_eq!(run("cpu", absent()), (Ok(Choice::Cpu { fallback_reason: None }), 0));

        for outcome in [ready(), absent(), MetalOutcome::Failed(PARITY.to_owned())] {
            assert_eq!(run("cuda", outcome), (Err(BackendRefusal::Unsupported(CUDA_UNSUPPORTED.to_owned())), 0));
        }
        for name in ["", "Metal", "CPU", "gpu", "rocm", "auto "] {
            assert_eq!(run(name, ready()), (Err(BackendRefusal::InvalidName), 0));
        }
    }

    #[test]
    fn refusals_before_the_file_is_read() {
        for requested in [RequestedBackend::Auto, RequestedBackend::Cpu] {
            assert_eq!(refuse_before_load(requested), Ok(()));
        }
        let metal = refuse_before_load(RequestedBackend::Metal);
        if cfg!(target_os = "macos") {
            assert_eq!(metal, Ok(()));
        } else {
            assert_eq!(metal, Err(BackendRefusal::Unsupported(METAL_NOT_COMPILED.to_owned())));
        }
        {
            // An injected failure lets `metal` through to `choose`, on this thread only.
            let _hook = test_hook::InjectedMetalFailure::new(PARITY);
            assert_eq!(refuse_before_load(RequestedBackend::Metal), Ok(()));
            let elsewhere = std::thread::spawn(|| refuse_before_load(RequestedBackend::Metal)).join().unwrap();
            assert_eq!(elsewhere, metal);
            {
                let _inner = test_hook::InjectedMetalFailure::new(CAPABILITY);
                assert_eq!(test_hook::injected_metal_failure().as_deref(), Some(CAPABILITY));
            }
            assert_eq!(test_hook::injected_metal_failure().as_deref(), Some(PARITY));
        }
        assert_eq!(test_hook::injected_metal_failure(), None);
        assert_eq!(refuse_before_load(RequestedBackend::Metal), metal);
    }

    #[test]
    fn refusal_codes_and_details() {
        let unsupported = BackendRefusal::Unsupported(PARITY.to_owned());
        assert_eq!(unsupported.code(), "unsupported_backend");
        assert_eq!(unsupported.detail(), Some(PARITY));
        assert_eq!(BackendRefusal::InvalidName.code(), "invalid_request");
        assert_eq!(BackendRefusal::InvalidName.detail(), None);
    }

    #[test]
    fn execution_objects_have_their_fixed_keys() {
        assert_eq!(Execution::Fixed { backend: "cpu" }.to_json().to_string(),
                   r#"{"backend":"cpu","fallback_reason":null}"#);
        let unpacked = Execution::Cpu {
            packed_bytes: 0, packed_bytes_needed: 100, packed_bytes_limit: 99, fallback_reason: Some(PARITY.to_owned()),
        };
        assert_eq!(unpacked.to_json(), json!({"backend":"cpu","cpu_packed":false,"packed_bytes":0,
            "packed_bytes_needed":100,"packed_bytes_limit":99,"fallback_reason":PARITY}));
        let packed = Execution::Cpu { packed_bytes: 100, packed_bytes_needed: 100, packed_bytes_limit: 100, fallback_reason: None };
        assert_eq!(packed.to_json()["cpu_packed"], true);
        let check = StartupCheckReport {
            passed: true, contract: "contract".into(), max_abs_diff: 0.5, max_scaled_diff: 0.25, bound: 0.02,
            max_scaled_diff_quantised_batch: 0.03125, bound_quantised_batch: 0.05,
        };
        let metal = Execution::Metal {
            packed_bytes_needed: 7, packed_bytes_limit: 8, device: "Apple M4 Max".into(), apple_family: 9,
            startup_check: check.clone(),
        };
        let value = metal.to_json();
        assert_eq!(value.to_string(), concat!(
            r#"{"backend":"metal","packed_bytes":0,"packed_bytes_needed":7,"packed_bytes_limit":8,"#,
            r#""fallback_reason":null,"metal_device":"Apple M4 Max","metal_family":"apple9","#,
            r#""startup_check":{"passed":true,"contract":"contract","max_abs_diff":0.5,"max_scaled_diff":0.25,"bound":0.02,"#,
            r#""max_scaled_diff_quantised_batch":0.03125,"bound_quantised_batch":0.05}}"#));
        assert!(value.get("cpu_packed").is_none());
        let none = Execution::Metal {
            packed_bytes_needed: 0, packed_bytes_limit: 0, device: "d".into(), apple_family: 0, startup_check: check,
        };
        assert_eq!(none.to_json()["metal_family"], Value::Null);
    }
}
