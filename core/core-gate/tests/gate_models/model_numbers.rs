//! A short number names one thing of a vault for good, and it is read both ways from the vault's rows alone
//! (row vault-ids-bind-a-number-once).

use core_base::{Id, Purpose, register::Name};
use core_gate::Gate;
use core_gate::kinds::model_numbers::LONG_BY_NAMED;
use core_replica::{MergeRule, Merged, merge_rows, rule_for};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Draft, Row, RowKey, Stamp, View, Want, WholeView, words};
use core_store::{Snapshot, Store, WriteHandle};
use proofs_harness::proptest::prelude::*;
use proofs_harness::{claim, join, two_copies, used_once};
use std::collections::BTreeMap;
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

impl Vault {
    fn new() -> Self {
        let (store, mut writer) = Store::open_in_memory();
        writer.keep_index(LONG_BY_NAMED);
        Self { store, writer }
    }

    fn now(&self) -> Snapshot {
        self.store.snapshot()
    }

    /// Lands a batch whole, or tells the word it is refused with.
    fn land(&mut self, batch: Batch) -> Result<(), Name> {
        let landed = self.writer.apply(Change::from_batch(batch, &stamp(1)));
        landed.map(|_| ()).map_err(|refused| refused.word)
    }
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.now().raw_rows()).finish()
    }
}

/// Rows in memory, in no store and with no index.
#[derive(Clone, Debug, Default, PartialEq)]
struct Rows(BTreeMap<RowKey, Row>);

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let under = |key: &RowKey| key.table == *table && key.key.starts_with(prefix);
        let rows = self.0.iter().filter(|(key, _)| under(key));
        rows.map(|(key, row)| (key.key.clone(), row.clone()))
            .collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

impl Rows {
    fn put(&mut self, draft: Draft, stamp: &Stamp) {
        let (key, row) = draft.stamped(stamp);
        self.0.insert(key, row);
    }
}

fn drafts(batch: &Batch) -> Vec<Draft> {
    let draft = |want: &Want| match want {
        Want::Put(draft) => draft.clone(),
        other => panic!("numbering only puts rows, not {other:?}"),
    };
    batch.wants.iter().map(draft).collect()
}

/// Two machines that both number things before they hear of each other. The tick has one machine do it; if two did,
/// no token would name one thing on one of them and another on the other.
struct Machine {
    rows: Rows,
    name: Id,
    clock: u64,
}

impl two_copies::Apart for Machine {
    type Copy = Machine;
    type Move = (bool, u8);
    type Sent = Rows;
    type Shown = Rows;

    fn start() -> (Machine, Machine) {
        let machine = |tag| Machine {
            rows: Rows::default(),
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
        let batch = Gate::number_subject(&copy.rows, prefix, id(&thing.to_string()), home());
        for draft in batch.iter().flat_map(drafts) {
            copy.rows.put(draft, &stamp);
        }
    }

    fn send(copy: &Machine) -> Rows {
        copy.rows.clone()
    }

    fn receive(copy: &mut Machine, sent: &Rows) {
        let kinds = core_gate::kinds::kinds();
        for (key, arriving) in &sent.0 {
            let Some(held) = copy.rows.get(key) else {
                copy.rows.0.insert(key.clone(), arriving.clone());
                continue;
            };
            let kind = kinds.iter().find(|kind| kind.name == arriving.kind);
            let rule = rule_for(kind, &key.table, MergeRule::LaterStamp);
            match merge_rows(rule, key, &held, arriving).unwrap() {
                Merged::Keep => {}
                Merged::Take(row) => drop(copy.rows.0.insert(key.clone(), row)),
                Merged::SetAside { .. } => panic!("a row of a plain table is not set aside"),
            }
        }
    }

    fn shown(copy: &Machine) -> Rows {
        copy.rows.clone()
    }

    fn rules(copy: &Machine) -> Result<(), String> {
        for thing in (0..6_u8).map(|thing| id(&thing.to_string())) {
            let Some(word) = Gate::model_id(&copy.rows, thing) else {
                continue;
            };
            let named = Gate::resolve_model_id(&copy.rows, &word);
            claim(named == Some(thing), "a token names what has it")?;
        }
        for (word, _) in copy.rows.scan(&LONG, b"") {
            let word = String::from_utf8(word).unwrap();
            let Some(thing) = Gate::resolve_model_id(&copy.rows, &word) else {
                continue;
            };
            let has = Gate::model_id(&copy.rows, thing);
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
        Vault::new()
    }

    fn takers() -> BoxedStrategy<u8> {
        (0..6_u8).boxed()
    }

    fn take(held: &mut Vault, taker: &u8) -> Option<String> {
        let thing = id(&taker.to_string());
        let batch = Gate::number_subject(&Rows::default(), "no", thing, home()).unwrap();
        let before = held.now().every_row();
        if let Err(word) = held.land(batch) {
            assert_eq!(word, words::STALE);
            assert_eq!(held.now().every_row(), before);
        }
        Gate::model_id(&held.now(), thing)
    }
}

join!(h3_one_thing_gets_the_first_number: used_once::at_most_one::<FirstNumber>());
