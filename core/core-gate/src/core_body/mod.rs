//! The core's own verbs, declared like a pack's (step 2, 4.1 rule 1). One file per notion; each
//! gives `pub(crate) fn verbs() -> Vec<crate::types::CoreVerb>`. Part A: Memory, Scope, Setting,
//! Pack, Project, Schedule. Part B: People, Grant, Machine, Secret, Line, Check-in, Replica, Vault.

pub mod part_a;
pub mod part_b;

use crate::types::CoreVerb;

/// Every verb of the core with its body, part A then part B.
pub(crate) fn all() -> Vec<CoreVerb> {
    let mut v = part_a::verbs();
    v.extend(part_b::verbs());
    v
}

#[cfg(test)]
mod count {
    /// Every verb of the core has one body and one name. The count is printed for the report:
    /// `cargo test -p core-gate --lib core_body::count -- --nocapture`.
    #[test]
    fn every_verb_of_the_core_is_declared_once() {
        let verbs = super::all();
        let names: std::collections::BTreeSet<String> = verbs.iter().map(|v| format!("{:?}", v.decl.name)).collect();
        println!("core verbs: {}", verbs.len());
        assert_eq!(names.len(), verbs.len(), "a verb of the core is declared twice");
    }
}
