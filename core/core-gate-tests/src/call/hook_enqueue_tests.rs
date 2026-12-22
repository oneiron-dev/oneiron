//! The door of a hook's enqueued call (`HookOutcome::Enqueue`; needs G177 and BUDGET-N2): through a rooted vault in
//! a temporary folder, by `open`, `call` and `tick` only, with the diary of `hook_reach_tests`.
//!
//! The pack `tally` declares one kind of work, `tally.count`, and a hook after the diary's write that enqueues it
//! with the arguments of the write. Its own Grant gives the power of the diary's write (so its hook is run) and
//! the power of its entry. The entry writes one mark for the try it is handed.

use super::hook_reach_tests::{WRITE, hook, on};
use crate::g1::at;
use crate::tick::TickBudget;
use crate::Gate;
use core_base::register::{Name};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, HookAt, OutcomeKind, Undo, VerbDecl, VerbPattern, Version, WorkDecl};
use core_rows::store::{KindDecl, Shape, View};

const TALLY: Name = Name::new("tally");
const MARK: Name = Name::new("tally.mark");
const COUNT: Name = Name::new("tally.count");
const FORM: Name = Name::new("tally.form");
const KEEP: Name = Name::new("tally.keep");

fn tally() -> Declaration {
    let mut d = Declaration::new(TALLY, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MARK, MARK, Shape::Table)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    // The entry of the kind of work: the verb of the kind's name, which only the core calls.
    let entry = VerbDecl::write(COUNT, FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[KEEP]);
    d.grant_asked.powers = [WRITE, entry.power.clone()].into_iter().collect();
    d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..entry }];
    d.work = vec![WorkDecl::new(COUNT)];
    d.hooks = vec![hook("tally.after_write", HookAt::After(on(&[VerbPattern::Exact(WRITE)])), &[OutcomeKind::Enqueue])];
    d
}

/// The marks the entry wrote: whether the act was the pack's own, and the bytes it was handed.
fn marks(gate: &Gate) -> Vec<(bool, Vec<u8>)> {
    gate.store.snapshot().scan(&MARK, b"").into_iter().filter_map(|(_, row)| row.read()).collect()
}

fn ticks(gate: &mut Gate, from: u64) {
    for ms in [from, from + 100, from + 200] {
        let report = gate.tick(at(ms), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
}
