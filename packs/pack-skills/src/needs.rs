// PORTED FROM crates/oneiron/src/skill_hub/admission.rs @ fc850abbb26 (lines 315-325)
// PORTED FROM crates/oneiron/src/skill_hub/import_receipt.rs @ fc850abbb26 (lines 573-583)
//! What a skill says it needs, read from its own files, and the one question a person answers at an admit: does the
//! candidate name more than the version in use (a widening). A need is a statement and grants nothing. Newness, a
//! trust tier and a scanner flag add no ask (ARCH-0053 #promise-gate-22, #promise-gate-23).

use std::collections::BTreeSet;

/// The needs a package names: programs, environment names, tool servers and tools.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilitySurface {
    pub bins: BTreeSet<String>,
    pub env: BTreeSet<String>,
    pub mcp: BTreeSet<String>,
    pub allowed_tools: BTreeSet<String>,
}

impl CapabilitySurface {
    /// Whether every need of `self` is also a need of `prior`.
    pub fn is_same_or_narrower_than(&self, prior: &Self) -> bool {
        self.bins.is_subset(&prior.bins)
            && self.env.is_subset(&prior.env)
            && self.mcp.is_subset(&prior.mcp)
            && self.allowed_tools.is_subset(&prior.allowed_tools)
    }
}

/// Every need as a permission label: `bin:`, `env:`, `mcp:` and `tool:`, in that order, each set in byte order.
pub fn permission_labels(surface: &CapabilitySurface) -> Vec<String> {
    [("bin", &surface.bins), ("env", &surface.env), ("mcp", &surface.mcp), ("tool", &surface.allowed_tools)]
        .into_iter()
        .flat_map(|(kind, values)| values.iter().map(move |value| format!("{kind}:{value}")))
        .collect()
}

/// Whether an admit asks a person (`skills.admit.ask_on_more_needs`): only when the candidate names a need the
/// version in use does not. With no version in use (a skill taken from a hub holds no admitted surface) any need is
/// a widening.
pub fn admit_widens_needs(candidate: &CapabilitySurface, in_use: Option<&CapabilitySurface>) -> bool {
    !candidate.is_same_or_narrower_than(in_use.unwrap_or(&CapabilitySurface::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn only_a_widening_asks_a_person() {
        let in_use = CapabilitySurface { env: set(&["A", "B"]), allowed_tools: set(&["read"]), ..Default::default() };
        let narrower = CapabilitySurface { env: set(&["A"]), ..Default::default() };
        let wider = CapabilitySurface { env: set(&["A"]), mcp: set(&["x"]), ..Default::default() };
        assert!(!admit_widens_needs(&narrower, Some(&in_use)));
        assert!(!admit_widens_needs(&in_use, Some(&in_use)));
        assert!(admit_widens_needs(&wider, Some(&in_use)));
        // A need moved to another kind is a widening: kinds are compared one by one.
        let moved = CapabilitySurface { bins: set(&["A"]), ..Default::default() };
        assert!(admit_widens_needs(&moved, Some(&in_use)));
        assert!(!admit_widens_needs(&CapabilitySurface::default(), None));
        assert!(admit_widens_needs(&narrower, None));
    }

    #[test]
    fn labels_name_each_need_by_its_kind() {
        let surface = CapabilitySurface {
            bins: set(&["git"]),
            env: set(&["Z", "A"]),
            mcp: set(&["files"]),
            allowed_tools: set(&["read"]),
        };
        assert_eq!(permission_labels(&surface), ["bin:git", "env:A", "env:Z", "mcp:files", "tool:read"]);
    }
}
