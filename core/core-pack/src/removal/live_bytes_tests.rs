//! PK1, PK12 over a pack's whole life: install, replace, upgrade, verdicts, removal, reinstall and forgetting in any
//! order never lose the bytes rows of a live kind are read by, and never put an older pin's bytes in force.
use crate::catalogue::{
    CatalogueRow, PackState, Verdict, accept_upgrade, drop_upgrade, forget, install, read_row, record_verdict, remove, replace, upgrade,
};
use crate::declaration::{BodyForm, ContentHash, Declaration, Pin, Version};
use crate::tests::{apply, notes, place, store_with_core};
use core_base::register::Name;
use core_rows::store::{Batch, Draft, RowKey, View};
use core_store::Store;
use proptest::prelude::*;
use std::collections::BTreeSet;

/// The versions a life draws from: 1 carries no code (it lands active), the others carry code (they land as
/// candidates); two share version 2 with different contents, so a replace has another hash to go to.
fn versions() -> Vec<Declaration> {
    let v = |major: u32, code: bool, word: Option<&'static str>| {
        let mut d = notes();
        d.version = Version::new(major, 0, 0);
        if code {
            d.body = BodyForm::Compiled;
        }
        d.words.error_words.extend(word.map(Name::new));
        d
    };
    vec![v(1, false, None), v(2, true, None), v(2, true, Some("notes.other")), v(3, true, None)]
}

fn pack() -> Name {
    Name::new("notes")
}

fn note_key(i: u32) -> RowKey {
    RowKey::new(Name::new("notes.note"), i.to_be_bytes().to_vec())
}

#[derive(Clone, Debug)]
enum Step {
    Install(usize),
    Replace(usize),
    Upgrade(usize),
    Verdict(bool),
    Accept,
    DropUpgrade,
    Remove,
    Forget,
    /// A row of the pack's kind lands while a pin is in force.
    WriteRow,
    /// A row of the pack's kind is imported while the pack is a candidate, refused or not: it is read by the
    /// candidate's bytes, whose hash is in no pin's `saw` once the candidate is replaced.
    ImportRow,
    /// Every row of the pack's kind goes.
    DeleteRows,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0..4usize).prop_map(Step::Install),
        (0..4usize).prop_map(Step::Replace),
        (0..4usize).prop_map(Step::Upgrade),
        any::<bool>().prop_map(Step::Verdict),
        Just(Step::Accept),
        Just(Step::DropUpgrade),
        Just(Step::Remove),
        Just(Step::Forget),
        Just(Step::WriteRow),
        Just(Step::WriteRow),
        Just(Step::ImportRow),
        Just(Step::DeleteRows),
    ]
}

fn row_of(store: &Store) -> Option<CatalogueRow> {
    read_row(&store.snapshot(), &pack()).expect("the catalogue row reads").map(|(_, row)| row)
}

/// The batch a step writes, or `None` when the life refuses it (a refused step writes nothing).
/// `written_under` gains the pin a landed row was written under; `chosen` follows the pin the row chose last.
fn run(store: &Store, step: &Step, keys: &mut Vec<RowKey>, written_under: &mut BTreeSet<Pin>, chosen: &mut Option<Pin>) -> Option<Batch> {
    let view = store.snapshot();
    let vs = versions();
    let row = row_of(store);
    match step {
        Step::Install(i) => install(&view, &vs[*i], place()).ok().map(|(row, batch)| {
            *chosen = Some(row.choice.pin);
            batch
        }),
        Step::Replace(i) => replace(&view, &vs[*i], place()).ok().map(|(row, batch)| {
            *chosen = Some(row.choice.pin);
            batch
        }),
        Step::Upgrade(i) => upgrade(&view, &vs[*i], place()).ok().map(|(_, batch)| batch),
        Step::Verdict(passed) => {
            let row = row?;
            let hash = row.upgrade.as_ref().map_or(row.choice.pin.hash, |up| up.pin.hash);
            record_verdict(&view, &pack(), Verdict { hash, passed: *passed }, place()).ok()
        }
        Step::Accept => {
            let up = row?.upgrade?.pin;
            accept_upgrade(&view, &pack(), true, place()).ok().inspect(|_| *chosen = Some(up))
        }
        Step::DropUpgrade => drop_upgrade(&view, &pack(), place()).ok(),
        Step::Remove => remove(&view, &pack(), place()).ok(),
        Step::Forget => forget(&view, &pack()).ok().inspect(|_| *chosen = None),
        Step::WriteRow => {
            let row = row?;
            let pin = row.pin_in_force().filter(|_| row.state == PackState::Active)?;
            let key = note_key(keys.len() as u32);
            keys.push(key.clone());
            written_under.insert(pin);
            Some(Batch::new().put(Draft::of(key, Name::new("notes.note"), place(), &"a note".to_string())))
        }
        Step::ImportRow => {
            let row = row?;
            let pin = Some(row.choice.pin).filter(|_| matches!(row.state, PackState::Candidate | PackState::RefusedCandidate))?;
            let key = note_key(keys.len() as u32);
            keys.push(key.clone());
            written_under.insert(pin);
            Some(Batch::new().put(Draft::of(key, Name::new("notes.note"), place(), &"an imported note".to_string())))
        }
        Step::DeleteRows => {
            written_under.clear();
            Some(keys.drain(..).fold(Batch::new(), Batch::delete))
        }
    }
}

/// The two halves of the property, after every step.
fn holds(store: &Store, written_under: &BTreeSet<Pin>, chosen: &Option<Pin>) -> Result<(), TestCaseError> {
    let row = row_of(store);
    // Never lost: every pin a live row was written under has its own bytes in the catalogue row.
    for pin in written_under {
        let row = row.as_ref().ok_or_else(|| TestCaseError::fail(format!("rows written under {pin:?} remain and the catalogue row is gone")))?;
        let bytes = row.held.get(&pin.hash).ok_or_else(|| TestCaseError::fail(format!("the bytes of {pin:?} are lost while its rows remain")))?;
        prop_assert_eq!(ContentHash::of(bytes), pin.hash);
    }
    let Some(row) = row else {
        prop_assert!(chosen.is_none(), "the row went without a forget or a candidate's removal");
        return Ok(());
    };
    // Never an older pin's: bytes are filed under their own hash, the row's pin is the one chosen last, and what is in
    // force reads as exactly that pin.
    for (hash, bytes) in &row.held {
        prop_assert_eq!(ContentHash::of(bytes), *hash);
    }
    prop_assert_eq!(Some(&row.choice.pin), chosen.as_ref());
    if row.state == PackState::Active {
        let pin = row.pin_in_force().expect("an active row has a pin in force");
        prop_assert_eq!(row.declaration(&pin.hash).expect("the pin in force reads").pin(), pin);
    }
    Ok(())
}

fn live(steps: &[Step]) -> Result<(), TestCaseError> {
    life(steps, false).map(|_| ())
}

/// A life in which every step must be taken (a refused step fails the case); the catalogue row at its end.
fn every_step_taken(steps: &[Step]) -> Option<CatalogueRow> {
    life(steps, true).expect("holds")
}

fn life(steps: &[Step], every_step_taken: bool) -> Result<Option<CatalogueRow>, TestCaseError> {
    let (store, mut w) = store_with_core();
    let (mut keys, mut written_under, mut chosen) = (Vec::new(), BTreeSet::new(), None);
    for step in steps {
        let before = (keys.clone(), written_under.clone(), chosen.clone());
        match run(&store, step, &mut keys, &mut written_under, &mut chosen) {
            Some(batch) => apply(&mut w, batch),
            None if every_step_taken => return Err(TestCaseError::fail(format!("the step {step:?} was refused"))),
            None => (keys, written_under, chosen) = before,
        }
        if chosen.is_some() && row_of(&store).is_none() {
            // A candidate whose row held nothing live left no row: nothing is chosen any more.
            chosen = None;
        }
        holds(&store, &written_under, &chosen)?;
    }
    Ok(row_of(&store))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    /// PK1, PK12: the bytes of a live kind are never lost and never those of an older pin, over install, upgrade,
    /// remove and reinstall in any order.
    #[test]
    fn pk1_pk12_the_bytes_of_a_live_kind_are_never_lost_and_never_an_older_pins_in_any_order_of_a_packs_life(
        steps in proptest::collection::vec(step(), 1..24),
    ) {
        live(&steps)?;
    }
}

/// PK1: an active pack with rows, removed and installed again as a candidate, then that candidate removed: the row
/// stays, removed, with the bytes its rows are read by (the second reader's point on the candidate's removal).
#[test]
fn pk1_a_reinstalled_candidate_removed_keeps_the_bytes_the_rows_of_the_pin_before_it_are_read_by() {
    let vs = versions();
    live(&[Step::Install(0), Step::WriteRow, Step::Remove, Step::Install(1), Step::Remove]).expect("holds");
    let (store, mut w) = store_with_core();
    for step in [Step::Install(0), Step::WriteRow, Step::Remove, Step::Install(1), Step::Remove] {
        let batch = run(&store, &step, &mut Vec::new(), &mut BTreeSet::new(), &mut None).expect("the step is taken");
        apply(&mut w, batch);
    }
    let row = row_of(&store).expect("the row stays");
    assert_eq!(row.state, PackState::Removed);
    assert!(row.held.contains_key(&vs[0].content_hash()));
    // Once no row of its kinds remains, the removed row is forgotten.
    let table = Name::new("notes.note");
    let keys = store.snapshot().scan(&table, b"").into_iter().map(|(k, _)| RowKey::new(table.clone(), k)).collect::<Vec<_>>();
    apply(&mut w, keys.into_iter().fold(Batch::new(), Batch::delete));
    apply(&mut w, forget(&store.snapshot(), &pack()).expect("forgets"));
    assert!(row_of(&store).is_none());
}

/// PK1: a pack installed again at an older version and upgraded to a version it held before: dropping that upgrade
/// keeps the bytes rows written under the earlier pin are read by.
#[test]
fn pk1_an_upgrade_dropped_keeps_the_bytes_of_a_pin_chosen_before_with_the_same_hash() {
    let row = every_step_taken(&[
        Step::Install(0),
        Step::Upgrade(1),
        Step::Verdict(true),
        Step::Accept,
        Step::WriteRow,
        Step::Remove,
        Step::Install(0),
        Step::Upgrade(1),
        Step::DropUpgrade,
    ])
    .expect("the row stays");
    assert!(row.upgrade.is_none(), "the drop was taken");
    assert!(row.held.contains_key(&versions()[1].content_hash()), "the bytes of the pin chosen before stay");
}

/// PK1, whatever the ancestry: a coded v2 installed as a candidate, a row of its kind imported, the candidate replaced
/// by v1 (so v2 is in no pin's `saw`), v1 brought into force, v2 staged as its upgrade, and then that upgrade going by
/// each of the three paths (dropped, superseded, the pack removed): the bytes of v2 stay while its row remains.
#[test]
fn pk1_an_upgrade_going_keeps_the_bytes_of_an_imported_candidates_rows_on_every_path() {
    let v2 = versions()[1].content_hash();
    let start = [Step::Install(1), Step::ImportRow, Step::Replace(0), Step::Verdict(true), Step::Upgrade(1)];
    for (path, last) in [("dropped", Step::DropUpgrade), ("superseded", Step::Upgrade(3)), ("removed", Step::Remove)] {
        let steps: Vec<Step> = start.iter().cloned().chain([last]).collect();
        let row = every_step_taken(&steps).expect("the row stays");
        assert!(row.upgrade.as_ref().is_none_or(|up| up.pin.hash != v2), "{path}: the upgrade to v2 went");
        assert!(row.held.contains_key(&v2), "{path}: the bytes the imported row is read by stay");
    }
}
