//! PK1 and PK12. Each generated edition declares the same single kind, so any note
//! makes every held declaration live. Its reader should be the last edition in force.
use crate::tests::{apply, n, notes, place, store_with_core};
use crate::{
    BodyForm, ContentHash, Declaration, PackState, Version, accept_upgrade, drop_upgrade, forget,
    install, kept_kinds, lift_hold, live_held, read_row, record_verdict, remove, replace,
    switch_off, switch_on, upgrade,
};
use core_rows::store::{Batch, Draft, RowKey, Shape};
use proptest::prelude::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
enum Flavor {
    Table,
    OtherText,
    Record,
}

#[derive(Clone, Copy, Debug)]
struct Edition(u32, bool, Flavor);

impl Edition {
    fn declaration(self) -> Declaration {
        let mut d = notes();
        d.version = Version::new(self.0, 0, 0);
        if self.1 {
            d.body = BodyForm::Compiled;
        }
        match self.2 {
            Flavor::Table => (),
            Flavor::OtherText => d.words.error_words.push(n("notes.other")),
            Flavor::Record => d.kinds[0].shape = Shape::Record,
        }
        d
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Install(Edition),
    Replace(Edition),
    Upgrade(Edition),
    Verdict(bool),
    LiftHold,
    Accept,
    DropUpgrade,
    SwitchOff,
    SwitchOn,
    Remove,
    Forget,
    Write,
    Import,
    Incoming,
    Delete,
}

fn change(edition: impl Strategy<Value = Edition> + Clone) -> impl Strategy<Value = Step> {
    prop_oneof![
        edition.clone().prop_map(Step::Install),
        edition.clone().prop_map(Step::Replace),
        edition.prop_map(Step::Upgrade),
        any::<bool>().prop_map(Step::Verdict),
        Just(Step::Accept),
        Just(Step::DropUpgrade),
        Just(Step::Remove),
    ]
}

fn lifetime() -> impl Strategy<Value = Step> {
    use Flavor::*;
    let editions = prop::sample::select(vec![
        Edition(1, false, Table),
        Edition(2, true, Table),
        Edition(2, true, OtherText),
        Edition(3, true, Table),
    ]);
    prop_oneof![
        7 => change(editions),
        1 => Just(Step::Forget),
        2 => Just(Step::Write),
        1 => Just(Step::Import),
        1 => Just(Step::Delete),
    ]
}

fn readers() -> impl Strategy<Value = Step> {
    let shape = prop_oneof![Just(Flavor::Table), Just(Flavor::Record)];
    let editions =
        (1u32..4, any::<bool>(), shape).prop_map(|(major, code, kind)| Edition(major, code, kind));
    prop_oneof![
        7 => change(editions),
        1 => Just(Step::LiftHold),
        1 => Just(Step::SwitchOff),
        1 => Just(Step::SwitchOn),
        1 => Just(Step::Incoming),
    ]
}

fn replay(steps: Vec<Step>) -> Result<(), TestCaseError> {
    use Step::*;
    let (store, mut w) = store_with_core();
    let pack = n("notes");
    let current = || read_row(&store.snapshot(), &pack).unwrap().map(|r| r.1);
    let key = |i: u32| RowKey::new(n("notes.note"), i.to_be_bytes().to_vec());
    let mut rows = 0;
    let mut written_under = BTreeSet::new();
    let mut active = Vec::new();
    let mut chosen = None;
    for step in steps {
        let view = store.snapshot();
        let before = current();
        let candidate = matches!(
            before.as_ref().map(|r| r.state),
            Some(PackState::Candidate | PackState::RefusedCandidate)
        );
        let result = match step {
            Install(v) => install(&view, &v.declaration(), place()).map(|r| r.1),
            Replace(v) => replace(&view, &v.declaration(), place()).map(|r| r.1),
            Upgrade(v) => upgrade(&view, &v.declaration(), place()).map(|r| r.1),
            Verdict(passed) => {
                let Some(r) = &before else { continue };
                let hash = r.upgrade.as_ref().map_or(r.choice.pin.hash, |u| u.pin.hash);
                record_verdict(&view, &pack, crate::Verdict { hash, passed }, place())
            }
            LiftHold => lift_hold(&view, &pack, place()),
            Accept => accept_upgrade(&view, &pack, true, place()),
            DropUpgrade => drop_upgrade(&view, &pack, place()),
            SwitchOff => switch_off(&view, &pack, place()),
            SwitchOn => switch_on(&view, &pack, place()),
            Remove => remove(&view, &pack, place()),
            Forget => forget(&view, &pack),
            Write
                if !before
                    .as_ref()
                    .is_some_and(|r| r.state == PackState::Active) =>
            {
                continue;
            }
            Import if !candidate => continue,
            Write | Import | Incoming => {
                if let Some(r) = &before {
                    written_under.insert(r.choice.pin.hash);
                }
                let note = Draft::of(key(rows), n("notes.note"), place(), &"a note".to_string());
                rows += 1;
                Ok(Batch::new().put(note))
            }
            Delete => {
                written_under.clear();
                let batch = (0..rows).map(key).fold(Batch::new(), Batch::delete);
                rows = 0;
                Ok(batch)
            }
        };
        let Ok(batch) = result else { continue };
        apply(&mut w, batch);
        match step {
            Install(v) | Replace(v) => chosen = Some(v.declaration().pin()),
            Accept => chosen = Some(before.unwrap().upgrade.unwrap().pin),
            Remove if candidate && rows == 0 => chosen = None,
            Forget => chosen = None,
            _ => (),
        }

        let now = current();
        prop_assert_eq!(now.as_ref().map(|r| &r.choice.pin), chosen.as_ref());
        let Some(row) = now else {
            prop_assert!(written_under.is_empty());
            active.clear();
            continue;
        };
        for hash in &written_under {
            prop_assert!(row.held.contains_key(hash), "missing bytes for {hash:?}");
        }
        for (hash, bytes) in &row.held {
            prop_assert_eq!(ContentHash::of(bytes), *hash);
        }
        if row.state == PackState::Active {
            let pin = chosen.as_ref().unwrap();
            prop_assert_eq!(row.pin_in_force(), chosen.clone());
            prop_assert_eq!(row.declaration(&pin.hash).unwrap().pin(), pin.clone());
            active.push(pin.hash);
        }
        active.retain(|h| row.held.contains_key(h));
        let live = live_held(&store.snapshot(), &row).unwrap();
        let expected = if rows == 0 {
            BTreeSet::new()
        } else {
            row.held.keys().copied().collect()
        };
        prop_assert_eq!(&live, &expected);
        let kinds = kept_kinds(&row, &live).unwrap();
        if let Some(last) = active.last() {
            prop_assert_eq!(kinds, row.declaration(last).unwrap().kinds);
        } else if rows == 0 {
            prop_assert!(kinds.is_empty());
        } else {
            // An imported note may precede activation of any reader.
            prop_assert!(
                live.iter()
                    .any(|h| row.declaration(h).unwrap().kinds == kinds)
            );
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn pk1_pk12_the_bytes_of_a_live_kind_are_never_lost_and_never_an_older_pins_in_any_order_of_a_packs_life(
        steps in prop::collection::vec(lifetime(), 1..24),
    ) {
        replay(steps)?;
    }

    #[test]
    fn pk1_the_declaration_that_reads_a_kind_was_in_force(
        steps in prop::collection::vec(readers(), 1..24),
    ) {
        replay(steps)?;
    }
}
