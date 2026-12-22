//! PK1: a kind's rows are read by the declaration they were written under, the last pin in force that declares the
//! kind; a declaration that never came into force (a candidate, removed or replaced; an upgrade never accepted) never
//! decides how another declaration's rows are read, whatever its hash.
use super::tests::{a_note, coded};
use super::{
    CatalogueRow, Verdict, accept_upgrade, drop_upgrade, install, kept_kinds, lift_hold, live_held, read_row,
    record_verdict, remove, replace, switch_off, switch_on, upgrade,
};
use crate::declaration::{ContentHash, Declaration, Version};
use crate::tests::{apply, notes, place, store_with_core};
use core_base::register::Name;
use core_rows::store::{KindDecl, Shape};
use proptest::prelude::*;
use std::collections::BTreeSet;

/// The notes pack at `major`, with or without code, declaring its one kind as a table or, `otherwise`, as records.
fn notes_as(major: u32, carries_code: bool, otherwise: bool) -> Declaration {
    let mut d = if carries_code { coded() } else { notes() };
    d.version = Version::new(major, 0, 0);
    if otherwise {
        d.kinds = vec![KindDecl::new(Name::new("notes.note"), Name::new("notes.note"), Shape::Record)];
    }
    d
}


/// One move of a pack's life, on the notes pack's versions 1 to 3 (with code or not, the note declared one way or the other).
#[derive(Clone, Debug)]
enum Step {
    Install(u32, bool, bool),
    Replace(u32, bool, bool),
    Upgrade(u32, bool, bool),
    Verdict(bool),
    LiftHold,
    Accept,
    DropUpgrade,
    SwitchOff,
    SwitchOn,
    Remove,
    WriteNote,
}

fn step() -> impl Strategy<Value = Step> {
    let decl = || (1u32..4, any::<bool>(), any::<bool>());
    prop_oneof![
        decl().prop_map(|(m, c, o)| Step::Install(m, c, o)),
        decl().prop_map(|(m, c, o)| Step::Replace(m, c, o)),
        decl().prop_map(|(m, c, o)| Step::Upgrade(m, c, o)),
        any::<bool>().prop_map(Step::Verdict),
        Just(Step::LiftHold),
        Just(Step::Accept),
        Just(Step::DropUpgrade),
        Just(Step::SwitchOff),
        Just(Step::SwitchOn),
        Just(Step::Remove),
        Just(Step::WriteNote),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    /// PK1 over the pack's whole life, in any order: every kind `kept_kinds` gives is a kind of a declaration that was in
    /// force on the row (the model records the pin in force after every move that leaves the row active), never one of a
    /// declaration that never was.
    #[test]
    fn pk1_the_declaration_that_reads_a_kind_was_in_force(steps in proptest::collection::vec(step(), 1..24)) {
        let (store, mut w) = store_with_core();
        let pack = notes().name;
        let mut ever: BTreeSet<_> = BTreeSet::new();
        let row = |store: &core_store::Store| -> Option<CatalogueRow> { read_row(&store.snapshot(), &pack).expect("reads").map(|r| r.1) };
        for s in steps {
            let view = store.snapshot();
            let batch = match s {
                Step::Install(m, c, o) => install(&view, &notes_as(m, c, o), place()).map(|r| r.1),
                Step::Replace(m, c, o) => replace(&view, &notes_as(m, c, o), place()).map(|r| r.1),
                Step::Upgrade(m, c, o) => upgrade(&view, &notes_as(m, c, o), place()).map(|r| r.1),
                Step::Verdict(passed) => match row(&store) {
                    Some(r) => {
                        let hash = r.upgrade.as_ref().map_or(r.choice.pin.hash, |u| u.pin.hash);
                        record_verdict(&view, &pack, Verdict { hash, passed }, place())
                    }
                    None => continue,
                },
                Step::LiftHold => lift_hold(&view, &pack, place()),
                Step::Accept => accept_upgrade(&view, &pack, true, place()),
                Step::DropUpgrade => drop_upgrade(&view, &pack, place()),
                Step::SwitchOff => switch_off(&view, &pack, place()),
                Step::SwitchOn => switch_on(&view, &pack, place()),
                Step::Remove => remove(&view, &pack, place()),
                Step::WriteNote => Ok(a_note()),
            };
            let Ok(batch) = batch else { continue };
            apply(&mut w, batch);
            let Some(now) = row(&store) else { continue };
            if now.state == super::PackState::Active {
                ever.extend(now.pin_in_force().map(|p| p.hash));
            }
            let live = live_held(&store.snapshot(), &now).expect("reads");
            let declares = |h: &ContentHash, kind: &KindDecl| now.declaration(h).is_ok_and(|d| d.kinds.contains(kind));
            let names = |h: &ContentHash, kind: &KindDecl| now.declaration(h).is_ok_and(|d| d.kinds.iter().any(|k| k.name == kind.name));
            for kind in kept_kinds(&now, &live).expect("reads") {
                let from_one_in_force = ever.iter().any(|h| declares(h, &kind));
                // A declaration never in force reads only a kind no live pin in force names: its own imported rows.
                let own_rows = live.iter().any(|h| declares(h, &kind)) && !now.was_in_force().iter().any(|h| live.contains(h) && names(h, &kind));
                prop_assert!(from_one_in_force || own_rows, "{:?} of {:?} is read by a declaration never in force", kind, now.state);
            }
        }
    }
}
