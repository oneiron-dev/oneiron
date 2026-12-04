//! The door of `machine.retire_key_record` and the stored inventory (the second reading of the encryption switch's
//! join, MED 4): one row that does not read as a registration stops no retirement.

use super::super::testing::*;
use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_gate_read::crypto_policy::store_registration;
use core_secret::inventory::TABLE_CAPSULE_REGISTRATION;
use core_rows::store::{Draft, RowKey};
use core_secret::{Keystore, PolicyRead};

const PURPOSE_MADE_HERE: Purpose = Purpose::new("gate.made_in_a_retirement_test");

/// The promise: a row of the inventory's table that does not read as a registration refuses no retirement (the
/// fold's guard is the log's naming; one bad row from any copy must not stop every retirement for good), and it
/// stays in the question's answer. The door: a registration that READS and names the record still refuses, with
/// the word that says a live capsule names it.
#[test]
fn one_row_of_the_inventory_that_does_not_read_refuses_no_retirement() {
    let mut bed = Bed::with_owner("ann");
    bed.folded.rooted = true;
    let record = core_machine::KeyRecordId(Id::of(PURPOSE_MADE_HERE, &[b"a key record"]));
    let retire = |bed: &Bed| bed.run(&verb("machine.retire_key_record"), person("ann"), "retire", &KeyRecordRef { record });
    let place = core_vault::log::log_place();

    let bad_key = RowKey::by_id(TABLE_CAPSULE_REGISTRATION, Id::of(PURPOSE_MADE_HERE, &[b"a row that is no registration"]));
    let bad = Draft::in_form(bad_key, core_secret::inventory::KIND_CAPSULE_REGISTRATION, place, &"no registration".to_string()).expect("a text encodes");
    bed.apply(Batch::new().put(bad));
    assert_eq!(Inventory::read(&bed.store.snapshot()).unreadable.len(), 1, "the question still answers the row");
    let answer = retire(&bed).expect("a row that does not read stops no retirement");
    assert_eq!(answer.acts.first().map(|draft| draft.kind.clone()), Some(core_machine::acts::KIND_KEY_RECORD_RETIRED));

    let to = Keystore::in_memory().receiving_key().expect("a receiving key");
    let (_, registered) = core_secret::seal_for_machine(&PolicyRead::never_changed(), &to, PURPOSE_MADE_HERE, b"bound", b"plain").and_then(core_secret::Sealing::sealed).expect("sealed").into_parts();
    let names_it = core_secret::Registration { key_records: vec![record.0], ..registered };
    bed.apply(store_registration(Batch::new(), place, &names_it));
    assert_eq!(word(retire(&bed)), core_machine::words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
}
