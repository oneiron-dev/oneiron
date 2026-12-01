//! What a launch scope can hold a workload to, and what a workload requires of it. A bound is a name
//! (`gpu.require.file_wall`); a requirement that ends in `.kernel` is met only by a bound the scope offers at that
//! strength. Tree kill, the cutoff with the engine stopped and emptiness are the least a scope must offer: a
//! scope without one of them runs no work.
//!
//! Ported from the old `crates/oneiron/src/job_workload/scope_bounds.rs`: values in, values out.
#![allow(unused_variables)]

use crate::forms::WorkloadPin;
use core_pack_api::base::register::Name;

/// The bounds without which a scope runs nothing. Old: `ScopeCapabilities::meets_minimum_contract`.
pub const MINIMUM_CONTRACT: &[Name] = &[Name::new("gpu.require.tree_kill"), Name::new("gpu.require.cutoff_without_engine"), Name::new("gpu.require.emptiness")];

/// True when `offered` holds every bound of [`MINIMUM_CONTRACT`].
pub fn meets_minimum_contract(offered: &[Name]) -> bool {
    todo!("port job_workload/scope_bounds.rs: ScopeCapabilities::meets_minimum_contract")
}

/// The requirements of `required` that `offered` does not meet, in the order asked.
/// Old: `ScopeCapabilities::missing`, `BoundRequirement::is_met_by`.
pub fn missing(offered: &[Name], required: &[Name]) -> Vec<Name> {
    todo!("port job_workload/scope_bounds.rs: ScopeCapabilities::missing")
}

/// What a launch of `pin` requires: the default bounds (`forms::REQUIRE_DEFAULT`), without the closed network
/// when the pin opens one, then the pin's own, each once.
pub fn required_of(pin: &WorkloadPin) -> Vec<Name> {
    todo!("the bounds a launch of this pin requires")
}
