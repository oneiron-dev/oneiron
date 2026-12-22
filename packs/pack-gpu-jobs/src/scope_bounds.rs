// PORTED FROM crates/oneiron/src/job_workload/scope_bounds.rs @ fc850abbb26
//! What a launch scope can hold a workload to, and what a workload requires of it. A bound is a name
//! (`gpu.require.file_wall`); a requirement that ends in `.kernel` is met only by a bound the scope offers at that
//! strength. Tree kill, the cutoff with the engine stopped and emptiness are the least a scope must offer: a
//! scope without one of them runs no work.
//!
//! Ported from the old `crates/oneiron/src/job_workload/scope_bounds.rs`: values in, values out.
use crate::fleet::disk;
use crate::forms::{NETWORK_NONE, REQUIRE_CLOSED_NETWORK, REQUIRE_DEFAULT, WorkloadPin};
use std::collections::BTreeSet;
use core_pack_api::base::register::Name;

/// The bounds without which a scope runs nothing. Old: `ScopeCapabilities::meets_minimum_contract`.
pub const MINIMUM_CONTRACT: &[Name] = &[Name::new("gpu.require.tree_kill"), Name::new("gpu.require.cutoff_without_engine"), Name::new("gpu.require.emptiness")];

/// True when `offered` holds every bound of [`MINIMUM_CONTRACT`].
pub fn meets_minimum_contract(offered: &[Name]) -> bool {
    missing(offered, MINIMUM_CONTRACT).is_empty()
}

/// The requirements of `required` that `offered` does not meet, in the order asked.
/// Old: `ScopeCapabilities::missing`, `BoundRequirement::is_met_by`.
pub fn missing(offered: &[Name], required: &[Name]) -> Vec<Name> {
    let offered: BTreeSet<&str> = offered.iter().map(Name::as_str).collect();
    required.iter().filter(|requirement| !is_met(&offered, requirement.as_str())).cloned().collect()
}

/// The strength a requirement asks for when it ends so: a scope that offers the bound only under supervision does
/// not meet it. Old: `BoundRequirement`'s `:kernel`.
const KERNEL_SUFFIX: &str = ".kernel";

/// Whether `offered` meets `requirement`: the bound at kernel strength meets both forms of it; the plain bound meets
/// only the plain requirement. Old: `BoundRequirement::is_met_by`.
fn is_met(offered: &BTreeSet<&str>, requirement: &str) -> bool {
    offered.contains(requirement) || (!requirement.ends_with(KERNEL_SUFFIX) && offered.contains(format!("{requirement}{KERNEL_SUFFIX}").as_str()))
}

/// What a launch of `pin` requires: the default bounds (`forms::REQUIRE_DEFAULT`), without the closed network
/// when the pin opens one, then the pin's own, each once. The disks a pin names are the one bound `disk::BOUND` of a
/// scope: which of them it is, the lease of the attempt says (`fleet::disk`).
pub fn required_of(pin: &WorkloadPin) -> Vec<Name> {
    let opens = pin.network != NETWORK_NONE;
    let defaults = REQUIRE_DEFAULT.iter().filter(|bound| !(opens && **bound == REQUIRE_CLOSED_NETWORK));
    let mut required: Vec<Name> = Vec::with_capacity(REQUIRE_DEFAULT.len() + pin.require.len());
    let mut seen = BTreeSet::new();
    for bound in defaults.chain(&pin.require) {
        let of_a_disk = Some(disk::BOUND).filter(|a_disk| bound.is_under(a_disk));
        let bound = of_a_disk.unwrap_or_else(|| bound.clone());
        if seen.insert(bound.clone()) {
            required.push(bound);
        }
    }
    required
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(texts: &[&'static str]) -> Vec<Name> {
        texts.iter().map(|text| Name::new(text)).collect()
    }

    /// The minimum contract: a scope without tree kill, the cutoff with the engine stopped or emptiness runs nothing,
    /// at whatever strength it offers them.
    #[test]
    fn a_scope_without_one_bound_of_the_minimum_contract_runs_nothing() {
        let all = names(&["gpu.require.tree_kill", "gpu.require.cutoff_without_engine.kernel", "gpu.require.emptiness"]);
        assert!(meets_minimum_contract(&all));
        assert!(!meets_minimum_contract(&all[1..]));
    }

    /// A requirement at kernel strength is met only by the bound offered at that strength; a plain one by either.
    #[test]
    fn a_kernel_requirement_is_met_only_at_kernel_strength() {
        let supervised = names(&["gpu.require.file_wall"]);
        let kernel = names(&["gpu.require.file_wall.kernel"]);
        let asked = names(&["gpu.require.file_wall.kernel", "gpu.require.file_wall"]);
        assert_eq!(missing(&supervised, &asked), names(&["gpu.require.file_wall.kernel"]));
        assert_eq!(missing(&kernel, &asked), Vec::<Name>::new());
    }

    /// A workload that opens a network does not require the closed network; its own bounds follow, each once.
    #[test]
    fn a_pin_that_opens_a_network_drops_the_closed_network_and_bounds_come_once() {
        let pin = |network: Name| WorkloadPin { spec: Vec::new(), scope_form: Name::new("a.form"), args: Vec::new(), request: Default::default(), network, require: names(&["gpu.require.file_wall", "gpu.require.memory_cap"]), outputs: Vec::new(), retry_safe: false, resumable: false };
        assert_eq!(required_of(&pin(NETWORK_NONE)), names(&["gpu.require.file_wall", "gpu.require.own_account", "gpu.require.closed_network", "gpu.require.memory_cap"]));
        assert_eq!(required_of(&pin(Name::new("egress"))), names(&["gpu.require.file_wall", "gpu.require.own_account", "gpu.require.memory_cap"]));
    }
}
