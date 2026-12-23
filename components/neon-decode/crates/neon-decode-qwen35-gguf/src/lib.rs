// SPDX-License-Identifier: Apache-2.0
//! Plain Qwen3.5 GGUF v3, GGML block formats and incremental inference.
//! Model descriptors hold offsets. Only a [`CpuPlan`] of a small model keeps
//! an expanded copy of the weights, up to [`PACKED_BYTES_AT_MOST`].

// The synthetic fixture generator `tests/support/tiny.rs`, compiled into
// [`startup_check`] as well as into the tests, names this crate by its
// package name; this makes that name resolve inside the library too.
extern crate self as neon_decode_qwen35_gguf;

mod cpu;
mod engine;
mod gguf;
mod quant;
#[cfg(target_os = "macos")]
pub mod metal;
pub mod startup_check;

/// The scalar definition of the graph, for tests and audits.
#[doc(hidden)]
pub use cpu::{forward as reference_forward, CpuCache as ReferenceCache};
pub use engine::{forward, CpuCache, CpuPlan, PACKED_BYTES_AT_MOST};
pub use gguf::{Hp, Model, Tensor};
pub use quant::{dequant, f16_to_f32, f32_to_f16, row_bytes};
pub use startup_check::StartupCheck;
pub type Result<T> = std::result::Result<T, String>;

/// True in a build with the `metal-tuning-env` feature: only then does the
/// Metal bridge read the seven `NEON_QWEN35_*` tuning and math environment
/// variables. A build without the feature compiles their defaults in.
pub const METAL_TUNING_ENV: bool = cfg!(feature = "metal-tuning-env");
