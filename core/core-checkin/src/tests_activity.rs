//! The ruling ERASE-WAIT (2 Dec 2026): an erase in a vault with two or more Owners is written to the vault's activity
//! log (who, what, when), where any Owner sees it.

use super::*;
use core_decls::grant::Holder;
use core_rows::store::{Draft, RowKey};

fn erase_of(row: RowKey, at: u64) -> EraseEntry {
    EraseEntry { by: Holder::person(person("owner1")), verb: Name::new("memory.erase"), at: Moment(at), what: Erased::Row(row) }
}

/// The id of an erase's act, as the Gate hands it to the body.
fn act(name: &str) -> Id {
    person(name).0
}

/// The promise "written to the vault's activity log": the entry lands in the erase's own commit, beside the delete
/// of the erased row, names who, the verb, the moment and the erased row's key, and stands after the row is gone;
/// the whole vault's erase writes one too, and the read gives them oldest first, from the stored rows.
#[test]
fn an_erase_entry_lands_in_the_erases_commit_names_who_verb_when_what_and_outlives_the_erased_row() {
    let mut v = Vault::new();
    let place = project_place("vault");
    let note = RowKey::new(Name::new("memory.record"), b"note-1".to_vec());
    v.apply(Batch::new().put(Draft::of(note.clone(), Name::new("memory.record"), place, &"a note".to_string()))).unwrap();
    let entry = erase_of(note.clone(), 20);
    v.apply(Batch::new().delete(note.clone()).and(record_erase(&entry, act("erase-1"), None, place))).unwrap();
    assert!(v.view().get(&note).is_none(), "the row is erased");
    let whole = EraseEntry { verb: Name::new("vault.erase"), at: Moment(30), what: Erased::WholeVault, ..entry.clone() };
    v.apply(record_erase(&whole, act("erase-2"), None, place)).unwrap();
    assert_eq!(read_erase_entries(&v.view()), vec![entry.clone(), whole], "who, verb, when and what, oldest first");
    let stored = v.view().get(&erase_entry_key(act("erase-1"))).expect("the entry is a stored row").read::<EraseEntry>();
    assert_eq!(stored.map(|e| e.what), Some(Erased::Row(note)), "the stored row names what was erased");
    assert!(v.apply(record_erase(&entry, act("erase-1"), None, place)).is_err(), "the same erase is entered once");
    assert!(kinds().iter().any(|k| k.name == KIND_ERASE_ENTRY && k.travels()), "the entry travels to every machine of the vault");
}

/// CK23 for the entries: when a person is erased, an entry they made stays as the vault's record with a stand-in
/// for who, and the entry of their own erase names "a person", so their id is nowhere in the table; a second erase
/// writes nothing.
#[test]
fn an_erased_persons_id_is_nowhere_in_the_erase_entries_and_their_entries_stay() {
    let mut v = Vault::new();
    let place = project_place("vault");
    let eraser = person("owner2");
    let made = EraseEntry { by: Holder::person(eraser), ..erase_of(RowKey::new(Name::new("memory.record"), b"note-1".to_vec()), 10) };
    let of_them = erase_of(RowKey::by_id(Name::new("people.person"), eraser.0), 20);
    v.apply(record_erase(&made, act("erase-1"), None, place).and(record_erase(&of_them, act("erase-2"), None, place))).unwrap();
    let keys: Vec<Vec<u8>> = v.view().scan(&TABLE_ACTIVITY, &[]).into_iter().map(|(key, _)| key).collect();
    v.apply(erase_person(&v.view(), eraser)).unwrap();
    let kept: Vec<Vec<u8>> = v.view().scan(&TABLE_ACTIVITY, &[]).into_iter().map(|(key, _)| key).collect();
    assert_eq!(kept, keys, "the keys, made from the acts, name nobody and stay");
    let entries = read_erase_entries(&v.view());
    assert_eq!(entries.len(), 2, "both entries stay");
    assert!(!format!("{entries:?}").contains(&format!("{:?}", eraser.0)), "the erased person's id is nowhere in the entries");
    assert_eq!((entries[0].verb.clone(), entries[0].at, entries[0].what.clone()), (made.verb, made.at, made.what), "what and when stay");
    assert_eq!(entries[1].what, Erased::Person);
    assert!(erase_person(&v.view(), eraser).is_empty(), "a second erase writes nothing");
}

/// MED 15 and MED 16 of the second reading of c-checkin-4: an entry's key is made from its act alone, so no key of
/// the table can be recomputed from a person's id; and when the person erased is the actor, the entry written in
/// the same commit names a stand-in as `by`, never them.
#[test]
fn an_erase_entry_is_keyed_by_its_act_and_a_persons_own_erase_names_a_stand_in() {
    let mut v = Vault::new();
    let place = project_place("vault");
    let them = person("owner2");
    let own = EraseEntry { by: Holder::person(them), what: Erased::Person, ..erase_of(RowKey::by_id(Name::new("people.person"), them.0), 20) };
    v.apply(record_erase(&own, act("erase-3"), Some(them), place)).unwrap();
    let stored: Vec<(Vec<u8>, EraseEntry)> = v.view().scan(&TABLE_ACTIVITY, &[]).into_iter().filter_map(|(k, row)| row.read::<EraseEntry>().map(|e| (k, e))).collect();
    assert_eq!(stored.len(), 1);
    assert_eq!(RowKey::new(TABLE_ACTIVITY, stored[0].0.clone()), erase_entry_key(act("erase-3")), "the key is the act's");
    assert_ne!(stored[0].1.by.person_id(), Some(them.0), "their own erase names a stand-in");
    assert!(!format!("{stored:?}").contains(&format!("{:?}", them.0)), "their id is nowhere in the row");
    assert_eq!((stored[0].1.verb.clone(), stored[0].1.at, stored[0].1.what.clone()), (own.verb, own.at, Erased::Person), "what and when stay");
}
