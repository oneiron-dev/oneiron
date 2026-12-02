//! Apple Neural Engine direct backend and its portable helpers (attributes, layout, limits).

pub mod attributes;
#[cfg(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64"))]
pub mod direct;
pub mod layout;
pub mod limits;

pub use attributes::{AneModelAttributes, AnePortSpec, AneProcedureSpec, parse_ane_attributes};
#[cfg(all(feature = "ane-direct", target_os = "macos", target_arch = "aarch64"))]
pub use direct::AneDirectRuntime;
pub use layout::SurfaceLayout;
pub use limits::{
    AneDirectConfig, CompileBudget, DEFAULT_ANE_QOS, DEFAULT_MAX_COMPILES_PER_PROCESS,
    process_compile_count,
};
