//! Need MQ-N2 through the entries of a rooted vault: a pack's open work about a row is ENDED by that row's erase,
//! in the erase's own commit, and its entry is never handed the work's key or bytes. The pack `kiln` shapes a pot
//! (a row of its own plain table) and enqueues the pot's firing about it; the firing's entry writes a line of ash.
//! Nothing here writes a row or ends work by hand: the Owner erases through `memory.erase` and his own confirm, and
//! an erase made on another machine arrives as the Gate lands what a peer sends (`plan.arrived`).

use core_base::register::{Name};
use core_decls::grant::powers;
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, Undo, VerbDecl, Version, WorkDecl};
use core_rows::store::{KindDecl, RowKey, Shape, View};

const KILN: Name = Name::new("kiln");
const POT: Name = Name::new("kiln.pot");
const ASH: Name = Name::new("kiln.ash");
const SHAPE: Name = Name::new("kiln.shape");
const FIRE: Name = Name::new("kiln.fire");
const FORM: Name = Name::new("kiln.form");
const KEEP: Name = Name::new("kiln.keep");

fn kiln() -> Declaration {
    let mut d = Declaration::new(KILN, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = [POT, ASH].into_iter().map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table)).collect();
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.verbs = vec![VerbDecl::write(SHAPE, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SHAPE }, &[KEEP])];
    // The entry of the kind of work: the verb of the kind's name, which only the core calls.
    let entry = VerbDecl::write(FIRE, FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[KEEP]);
    d.grant_asked.powers.insert(powers::WORK);
    d.grant_asked.powers.insert(entry.power.clone());
    d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..entry });
    d.work = vec![WorkDecl::new(FIRE)];
    d
}

fn pot(name: &str) -> RowKey {
    RowKey::new(POT, name.as_bytes().to_vec())
}

fn ash(gate: &crate::Gate) -> Vec<String> {
    gate.store.snapshot().scan(&ASH, b"").into_iter().filter_map(|(_, row)| row.read::<String>()).collect()
}

fn queued(gate: &crate::Gate) -> usize {
    core_run::pack_work_queued(&gate.store.snapshot()).len()
}
