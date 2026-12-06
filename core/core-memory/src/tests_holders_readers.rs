//! The served floor, run 1's short mend, piece 3: the erase of a person writes every holders list that names them
//! again without them; the list written again keeps the readers of the list it replaces.

use crate::holders::{holders_key, holders_without};
use core_base::fingerprint::{Id, Purpose};
use core_rows::memory::{Holder, Holders, KIND_HOLDERS};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, RowKey, Stamp, Want};
use core_store::Store;

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.memory.holders"), &[s.as_bytes()])
}

#[test]
fn servedfloor_a_holders_list_written_again_without_an_erased_person_keeps_its_readers() {
    let (store, mut w) = Store::open_in_memory();
    let place = Place::whole_world(id("w"));
    let row = RowKey::by_id(core_base::register::Name::new("test.held"), id("row"));
    let readers = Readers::named([id("member-a")]);
    let list = Holders { named: vec![Holder::Person(id("member-a")), Holder::Person(id("member-b"))] };
    let draft = crate::stored::draft(holders_key(&row), KIND_HOLDERS, place, &list).with_readers(Some(readers.clone()));
    let stamp = Stamp { who: id("owner"), when: Moment(1), basis: id("act"), machine: id("m") };
    w.apply(Change::from_batch(Batch::new().put(draft), &stamp)).expect("the list lands");
    let batch = holders_without(&store.snapshot(), id("member-b"));
    let written: Vec<_> = batch.wants.iter().filter_map(|w| match w {
        Want::Put(d) => Some(d.readers.clone()),
        _ => None,
    }).collect();
    assert_eq!(written, vec![Some(readers)], "the list written again keeps the readers of the list it replaces");
}
