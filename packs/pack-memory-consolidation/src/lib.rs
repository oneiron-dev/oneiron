//! Consolidation of memory: what the vault should now believe. This first part holds the pure rules of the old
//! consolidation, ported ahead of the pack's build: values in, values out. PORTED.md names each module's old
//! file, its functions, and what is left for the pack's first build.

pub mod cohort;
pub mod demotion;
pub mod evidence;
pub mod heads;
pub mod lanes;
pub mod preference;
pub mod quote;
pub mod retry_close;
pub mod selection;
pub mod strength;
pub mod trust;
