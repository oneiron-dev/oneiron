//! The core's own verbs, declared like a pack's (step 2, 4.1 rule 1). One file per notion; each
//! gives `pub(crate) fn verbs() -> Vec<crate::types::CoreVerb>`. Part A: Memory, Scope, Setting,
//! Pack, Project, Schedule. Part B: People, Grant, Machine, Secret, Line, Check-in, Replica, Vault.

pub mod part_a;
pub mod part_b;

use crate::types::CoreVerb;

/// Every verb of the core with its body, part A then part B.
pub fn all() -> Vec<CoreVerb> {
    let mut v = part_a::verbs();
    v.extend(part_b::verbs());
    v
}

/// What THIS call of a core verb reaches beyond the effects its verb declares for every call (card
/// T15): a guarded effect bound to the change and not to the verb. The Gate's door asks it once per
/// act, with the view its judgement read, and hands the answer to `core_checkin::undeclared_guarded`
/// beside the verb's declared effects. A verb with no such effect reaches nothing more.
pub fn reaches(
    verb: &core_base::register::Name,
    cx: &core_pack_api::ActContext,
    view: &dyn core_rows::store::View,
    input: &[u8],
    facts: &crate::types::CoreFacts<'_>,
) -> Result<std::collections::BTreeSet<core_base::register::Name>, core_base::register::Refusal> {
    if *verb == part_b::checkin::WRITE_MODE_ROW {
        part_b::checkin::mode_change_reaches(view, input)
    } else if *verb == part_a::setting::SET || *verb == part_a::setting::CLEAR {
        part_a::setting::change_reaches(verb, cx, view, input, facts)
    } else if part_a::pack::BRING_INTO_FORCE.contains(verb) {
        part_a::pack::reaches(verb, cx, view, input, facts)
    } else {
        Ok(Default::default())
    }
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
