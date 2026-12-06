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

/// The ruling ERASE-WAIT: the entry of an erase in the vault's activity, for the batch of the act that erases, so
/// both land in one commit or neither does. Every verb of the class `checkin.class.erase` joins it (memory.erase,
/// secret.erase, vault.erase). It sits at the vault's log place, where the vault's Owners read it, whatever place
/// the erased row had; it is keyed by the act. `erased` is the person the act erases, if any: their id is written
/// nowhere in it. It reaches Check-in's table of entries and nothing else.
pub(crate) fn erase_entry(
    cx: &core_pack_api::ActContext,
    verb: core_base::register::Name,
    what: core_checkin::Erased,
    erased: Option<core_people::PersonId>,
) -> core_rows::store::Batch {
    let entry = core_checkin::EraseEntry { by: cx.actor, verb, at: cx.at, what };
    core_checkin::record_erase(&entry, cx.act, erased, core_vault::log::log_place())
}

/// What THIS call of a core verb reaches beyond the effects its verb declares for every call (card
/// T15): a guarded effect bound to the change and not to the verb. The Gate's door asks it once per
/// act, with the view its judgement read, and hands the answer to `core_checkin::undeclared_guarded`
/// beside the verb's declared effects. A verb with no such effect reaches nothing more. The effect that says a verb
/// is an export (`checkin.effect.export`, card T10: the Owner's own export) is no such effect: it is not guarded
/// and both exports declare it for every call, so the door reads it from the declaration and nothing is answered here.
pub fn reaches(
    verb: &core_base::register::Name,
    cx: &core_pack_api::ActContext,
    view: &dyn core_rows::store::View,
    input: &[u8],
    facts: &crate::types::CoreFacts<'_>,
) -> Result<std::collections::BTreeSet<core_base::register::Name>, core_base::register::Refusal> {
    if *verb == part_b::checkin::WRITE_MODE_ROW {
        part_b::checkin::mode_change_reaches(view, input)
    } else if part_a::setting::changes_a_value(verb) {
        part_a::setting::change_reaches(verb, cx, view, input, facts)
    } else if *verb == part_a::scope::ADD_TO_ROOM || *verb == part_a::scope::ADD_TO_THREAD {
        part_a::scope::add_reaches(verb, cx, input, facts)
    } else if part_a::pack::BRING_INTO_FORCE.contains(verb) {
        part_a::pack::reaches(verb, cx, view, input, facts)
    } else {
        Ok(std::collections::BTreeSet::new())
    }
}

/// The chain of parents a judgement at `place` reads: Project's links for a place inside a project, the place alone
/// for a whole world. ONE rule for Setting's read (`setting::read_at`) and for the reach of a read by id
/// ([`WithinReach`]), so the two cannot differ on a Grant that sits at a parent project.
pub(crate) fn chain_at(
    view: &dyn core_rows::store::View,
    place: &core_rows::scope::Place,
) -> Result<core_scope::ParentChain, core_base::register::Refusal> {
    match place.project {
        core_rows::scope::Axis::One(project) => core_project::parent_chain(view, core_project::ProjectId(project)),
        core_rows::scope::Axis::Whole => Ok(core_scope::ParentChain::alone(*place)),
    }
}

/// The rows a read by id may answer from: those within the caller's reach. A row is within reach when it sits inside
/// the place the call was judged at (there the Gate proved the caller's power), or when Grant says the caller holds
/// the verb's power at the row's own place now. A body of the core is handed the whole view, so a read that names a
/// thing by its id or lists things of many places (a line, a project, its seats, its parents, the Grants, the due
/// jobs, an erase's report, an item's Setting) reads through this: a thing beyond the caller's reach
/// is, for the notion's reader, not there, and the answer is the same word and the same bytes as for a thing that
/// does not exist. The reach is judged from the row's own place, the context, the folded Grants and the chain of the
/// place's project (Project's links, read through the same view), and the row is read once.
///
/// What this type cannot hold: a row's place is known only from the row (a key is a table and an id, and the seam's
/// `View` has no read of a place alone), so the inner view has read a row when its reach is judged. The judgement
/// comes before the row is handed to the notion's reader, never before the inner view's read.
// TRIAL[join-reach-before-read]: an inner view that records what it gives (the Gate's narrowed view) has recorded a row this type then hides, so the Gate's list of what a read was shown can name a thing beyond the caller's reach. No line of this crate mends it: the body is handed one view, and that view records. The mend is where the row is recorded: the Gate hands a core body's read a view that records only what the body's reader was given (this type's judgement, as a rule of the narrowed view), or hands this type a second view of the same commit that does not record, to read the place from.
pub(crate) struct WithinReach<'a> {
    view: &'a dyn core_rows::store::View,
    cx: &'a core_pack_api::ActContext,
    facts: &'a crate::types::CoreFacts<'a>,
    power: core_base::register::Name,
}

pub(crate) fn within_reach<'a>(
    cx: &'a core_pack_api::ActContext,
    view: &'a dyn core_rows::store::View,
    facts: &'a crate::types::CoreFacts<'a>,
    power: core_base::register::Name,
) -> WithinReach<'a> {
    WithinReach { view, cx, facts, power }
}

impl WithinReach<'_> {
    /// True when a row at `place` is within the caller's reach for the verb's power.
    pub(crate) fn covers(&self, place: &core_rows::scope::Place) -> bool {
        place.is_inside(&self.cx.place) || self.holds(&core_grant::Reach::At(*place), place)
    }

    /// The same judgement for a thing the fold holds and no row carries: a Grant, by the reach it was given at.
    pub(crate) fn covers_reach(&self, reach: &core_grant::Reach) -> bool {
        match reach {
            core_grant::Reach::At(place) => self.covers(place),
            core_grant::Reach::Vault => self.holds(reach, &self.cx.place),
        }
    }

    /// Grant's answer: the caller holds the verb's power at `reach` now.
    fn holds(&self, reach: &core_grant::Reach, chain_of: &core_rows::scope::Place) -> bool {
        let f = self.facts.folded;
        // The project's real chain, as Setting's read takes it: a Grant at a parent project reaches a row of a
        // sub-project. A chain that does not read is judged at the place alone, the narrower answer.
        let chain = chain_at(self.view, chain_of).unwrap_or_else(|_| core_scope::ParentChain::alone(*chain_of));
        core_grant::judge_with(&self.cx.actor, &self.power, reach, &f.grant, f.role_table(), &f.people, &chain, self.facts.times.authority).into_result().is_ok()
    }
}

impl core_rows::store::View for WithinReach<'_> {
    fn get(&self, key: &core_rows::store::RowKey) -> Option<core_rows::store::Row> {
        self.view.get(key).filter(|row| self.covers(&row.place))
    }
    fn scan(&self, table: &core_base::register::Name, prefix: &[u8]) -> Vec<(Vec<u8>, core_rows::store::Row)> {
        self.view.scan(table, prefix).into_iter().filter(|(_, row)| self.covers(&row.place)).collect()
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

#[cfg(test)]
mod count {
    /// Old-fix property GA27(2): thin bodies, one file per notion, stand for the old per-verb bodies, each verb once.
    /// Every verb of the core has one body and one name. The count is printed for the report:
    /// `cargo test -p core-gate --lib core_body::count -- --nocapture`.
    #[test]
    fn every_verb_of_the_core_is_declared_once() {
        let verbs = super::all();
        let names: std::collections::BTreeSet<String> = verbs.iter().map(|v| format!("{:?}", v.decl.name)).collect();
        println!("core verbs: {}", verbs.len());
        assert_eq!(names.len(), verbs.len(), "a verb of the core is declared twice");
    }

    #[test]
    fn tmp_print_forms() {
        for v in super::all() {
            println!("FORMROW {} {} {}", v.decl.name, v.decl.input, v.decl.output);
        }
    }
}
