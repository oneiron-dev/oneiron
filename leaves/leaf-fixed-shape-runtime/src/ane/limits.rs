//! Process-wide ANE compile counter and configurable cap.
//!
//! Apple's Neural Engine daemon is reported to stop compiling new in-memory programs
//! around ~119 compiles per process. We count cold compiles (cache hits do not count)
//! and refuse before hitting the daemon limit (default cap: 100).

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::error::{Error, ErrorCode};

/// Default maximum cold ANE compilations allowed in a single process.
pub const DEFAULT_MAX_COMPILES_PER_PROCESS: usize = 100;

/// Default QoS value passed to `compileWithQoS:`, `loadWithQoS:`, `evaluateWithQoS:`, and
/// `unloadWithQoS:` (matching the M4 harness measurements).
pub const DEFAULT_ANE_QOS: u32 = 21;

/// Configuration for the direct ANE backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AneDirectConfig {
    /// QoS passed to AppleNeuralEngine.framework calls (default: `21`).
    /// The caller's thread QoS is left untouched.
    pub qos: u32,
    /// Maximum cold compiles allowed in this process before refusing (default: `100`).
    pub max_compiles_per_process: usize,
}

impl Default for AneDirectConfig {
    fn default() -> Self {
        Self {
            qos: DEFAULT_ANE_QOS,
            max_compiles_per_process: DEFAULT_MAX_COMPILES_PER_PROCESS,
        }
    }
}

/// Atomic compile-count tracker with a configurable ceiling.
#[derive(Debug)]
pub struct CompileBudget {
    used: AtomicUsize,
}

impl CompileBudget {
    /// Creates a new tracker initialized to zero compiles.
    pub const fn new() -> Self {
        Self {
            used: AtomicUsize::new(0),
        }
    }

    /// Number of cold compiles reserved so far.
    pub fn count(&self) -> usize {
        self.used.load(Ordering::Acquire)
    }

    /// Atomically reserves one compile slot if `count() < cap`, returning the new count.
    /// Returns [`ErrorCode::CompileLimitReached`] without incrementing if the cap is reached.
    pub fn try_acquire(&self, cap: usize) -> Result<usize, Error> {
        let mut current = self.used.load(Ordering::Acquire);
        loop {
            if current >= cap {
                return Err(Error::new(
                    ErrorCode::CompileLimitReached,
                    format!("process ANE compile limit reached ({current}/{cap})"),
                ));
            }
            match self.used.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Ok(current + 1),
                Err(observed) => current = observed,
            }
        }
    }
}

impl Default for CompileBudget {
    fn default() -> Self {
        Self::new()
    }
}

static PROCESS_COMPILE_BUDGET: CompileBudget = CompileBudget::new();

/// Returns the number of cold ANE compiles attempted by this process so far.
pub fn process_compile_count() -> usize {
    PROCESS_COMPILE_BUDGET.count()
}

/// Reserves one slot in the process-wide compile budget.
#[cfg_attr(
    not(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64")),
    allow(dead_code)
)]
pub(crate) fn acquire_process_compile_slot(cap: usize) -> Result<usize, Error> {
    PROCESS_COMPILE_BUDGET.try_acquire(cap)
}
