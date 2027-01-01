//! A short number names one thing of a vault for good, and it is read both ways from the vault's rows alone
//! (row vault-ids-bind-a-number-once).

use core_base::{Id, Purpose, register::Name};
use core_gate::Gate;
use core_gate::kinds::model_numbers::LONG_BY_NAMED;
use core_replica::{MergeRule, Merged, merge_rows, rule_for};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Change, Stamp, View, Want, WholeView, words};
use core_store::{Store, WriteHandle};
use proofs_harness::proptest::prelude::*;
use proofs_harness::twin_vaults::ModelView;
use proofs_harness::{claim, join, two_copies, used_once};
use std::fmt;

const LONG: Name = Name::new("gate.model_long");

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test.gate.model_numbers"), &[tag.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("world"))
}

fn stamp(when: u64) -> Stamp {
    Stamp {
        who: id("owner"),
        when: Moment(when),
        basis: id("act"),
        machine: id("machine"),
    }
}

/// One vault's rows, with the index the Gate has the Store keep.
struct Vault {
    store: Store,
    writer: WriteHandle,
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.store.snapshot().raw_rows())
            .finish()
    }
}

/// Two machines that both number things before they hear of each other. The tick has one machine do it; if two did,
/// no token would name one thing on one of them and another on the other.
struct Machine {
    view: ModelView,
    name: Id,
    clock: u64,
}

impl two_copies::Apart for Machine {
    type Copy = Machine;
    type Move = (bool, u8);
    type Sent = ModelView;
    type Shown = ModelView;

    fn start() -> (Machine, Machine) {
        let machine = |tag| Machine {
            view: ModelView::default(),
            name: id(tag),
            clock: 0,
        };
        (machine("one"), machine("two"))
    }

    fn moves() -> BoxedStrategy<(bool, u8)> {
        (any::<bool>(), 0..6_u8).boxed()
    }

    fn make(copy: &mut Machine, (note, thing): &(bool, u8)) {
        let prefix = if *note { "no" } else { "tn" };
        copy.clock += 1;
        let stamp = Stamp {
            machine: copy.name,
            ..stamp(copy.clock)
        };
        let thing = id(&thing.to_string());
        if let Some(batch) = Gate::number_subject(&copy.view, prefix, thing, home()) {
            for want in batch.wants {
                let Want::Put(draft) = want else {
                    panic!("numbering only puts rows, got {want:?}")
                };
                let (key, row) = draft.stamped(&stamp);
                copy.view.rows.insert(key, row);
            }
        }
    }

    fn send(copy: &Machine) -> ModelView {
        copy.view.clone()
    }

    fn receive(copy: &mut Machine, sent: &ModelView) {
        let kinds = core_gate::kinds::kinds();
        for (key, arriving) in &sent.rows {
            let Some(held) = copy.view.get(key) else {
                copy.view.rows.insert(key.clone(), arriving.clone());
                continue;
            };
            let kind = kinds.iter().find(|kind| kind.name == arriving.kind);
            let rule = rule_for(kind, &key.table, MergeRule::LaterStamp);
            match merge_rows(rule, key, &held, arriving).unwrap() {
                Merged::Keep => {}
                Merged::Take(row) => drop(copy.view.rows.insert(key.clone(), row)),
                Merged::SetAside { .. } => panic!("a row of a plain table is not set aside"),
            }
        }
    }

    fn shown(copy: &Machine) -> ModelView {
        copy.view.clone()
    }

    fn rules(copy: &Machine) -> Result<(), String> {
        for thing in (0..6_u8).map(|thing| id(&thing.to_string())) {
            let Some(word) = Gate::model_id(&copy.view, thing) else {
                continue;
            };
            let named = Gate::resolve_model_id(&copy.view, &word);
            claim(named == Some(thing), "a token names what has it")?;
        }
        for (word, _) in copy.view.scan(&LONG, b"") {
            let word = String::from_utf8(word).unwrap();
            let Some(thing) = Gate::resolve_model_id(&copy.view, &word) else {
                continue;
            };
            let has = Gate::model_id(&copy.view, thing);
            claim(has == Some(word), "what a token names has that token")?;
        }
        Ok(())
    }
}

join!(h2_two_machines_that_number_apart_agree_when_they_meet: two_copies::converge::<Machine>());

/// The number `no1`, planned for many things from one state: the batches land in any order, and again.
struct FirstNumber;

impl used_once::UsedOnce for FirstNumber {
    type Held = Vault;
    type Taker = u8;
    type Outcome = String;

    fn fresh() -> Vault {
        let (store, mut writer) = Store::open_in_memory();
        writer.keep_index(LONG_BY_NAMED);
        Vault { store, writer }
    }

    fn takers() -> BoxedStrategy<u8> {
        (0..6_u8).boxed()
    }

    fn take(held: &mut Vault, taker: &u8) -> Option<String> {
        let thing = id(&taker.to_string());
        let batch = Gate::number_subject(&ModelView::default(), "no", thing, home()).unwrap();
        let before = held.store.snapshot().every_row();
        if let Err(refusal) = held.writer.apply(Change::from_batch(batch, &stamp(1))) {
            assert_eq!(refusal.word, words::STALE);
            assert_eq!(held.store.snapshot().every_row(), before);
        }
        Gate::model_id(&held.store.snapshot(), thing)
    }
}

join!(h3_one_thing_gets_the_first_number: used_once::at_most_one::<FirstNumber>());
