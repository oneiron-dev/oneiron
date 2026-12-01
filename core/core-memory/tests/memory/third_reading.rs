//! The doors the reading of the second mend found open, each proved shut: an erase that missed a row whose key
//! is not in parts, a door that answered a body what it read in Memory's side rows, a document rewritten through
//! the view-trusting door, an erase whose reach followed the order of two marks, and a row hung under an erased row.

use super::body_moves::{Vault, human};
use super::erased_with::{VOICEPRINT, declared, register, vault};
use core_memory::*;
use core_rows::store::{Batch, Draft, RowKey, View, key_in_parts};

fn plain(key: &RowKey) -> Draft {
    Draft::of(key.clone(), key.table.clone(), super::body_moves::whole(), &"bytes of the pack's own".to_string())
}
fn put(v: &mut Vault, at: u64, key: &RowKey) {
    v.apply(&human(at), Batch::new().put(plain(key)));
}
fn under(of: &RowKey, more: &[u8]) -> RowKey {
    RowKey::new(VOICEPRINT, [of.key.as_slice(), more].concat())
}

/// The door: a pack's plain row with no sources is a bare draft in its body's batch, so no move of Memory's sees
/// its key. One keyed `<person id>` + `print`, or + a number, is not in parts, and the boundary of a part made
/// the erase of the person MISS it. A key that does not keep the rule of parts goes with every row whose key it
/// starts with, as before the boundary: too much is taken rather than too little.
#[test]
fn an_erase_takes_a_row_whose_key_is_under_the_erased_rows_key_and_is_not_in_parts() {
    let kinds = register(declared());
    let rows_not_in_parts = |person: &RowKey| [under(person, b"print"), under(person, &7u64.to_be_bytes())];

    let (mut v, r, _, _) = vault();
    let loose = rows_not_in_parts(&r.person);
    for key in &loose {
        assert!(!key_in_parts(&key.key), "the key keeps no rule of parts");
        put(&mut v, 12, key);
    }
    put(&mut v, 12, &rows_not_in_parts(&r.other_person)[0]);
    let (statement, taken) = erase_taken_with(&v.view(), &kinds, &human(30), &r.person).expect("the erase");
    assert!(loose.iter().all(|key| statement.reach.iter().any(|x| x.key == *key && x.why == Reach::PartOf(r.person.clone()))), "both rows are in the statement");
    v.apply(&human(30), taken);
    assert!(loose.iter().all(|key| v.view().get(key).is_none()), "no row under the person's key outlives the erase");
    assert!(v.view().get(&rows_not_in_parts(&r.other_person)[0]).is_some() && v.view().get(&r.other_voiceprint).is_some(), "another person's rows stay");

    // A delete takes them too, and a key in parts still hangs only where a part begins.
    let (mut v, r, _, _) = vault();
    let (one, ten) = (under(&r.person, b"/1"), under(&r.person, b"/10"));
    for key in rows_not_in_parts(&r.person).iter().chain([&one, &ten]) {
        put(&mut v, 12, key);
    }
    let (statement, _) = delete_with(&v.view(), &kinds, &human(20), &one, DeleteCause::Asked).expect("the delete of one part");
    assert_eq!(statement.keys(), vec![one.clone()], "a sibling in parts and a row of the person's that is not in parts stay");
    let (statement, _) = delete_with(&v.view(), &kinds, &human(21), &r.person, DeleteCause::Asked).expect("the delete of the person");
    assert!(rows_not_in_parts(&r.person).iter().chain([&one, &ten]).all(|key| statement.keys().contains(key)));
}
