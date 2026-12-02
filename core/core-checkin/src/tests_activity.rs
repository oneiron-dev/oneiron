//! The ruling ERASE-WAIT (2 Dec 2026): an erase in a vault with two or more Owners is written to the vault's activity
//! log (who, what, when), where any Owner sees it.

use super::*;
use core_decls::grant::Holder;
use core_rows::store::{Draft, RowKey};

fn erase_of(row: RowKey, at: u64) -> EraseEntry {
    EraseEntry { by: Holder::person(person("owner1")), verb: Name::new("memory.erase"), at: Moment(at), what: Erased::Row(row) }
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
    v.apply(Batch::new().delete(note.clone()).and(record_erase(&entry, place))).unwrap();
    assert!(v.view().get(&note).is_none(), "the row is erased");
    let whole = EraseEntry { verb: Name::new("vault.erase"), at: Moment(30), what: Erased::WholeVault, ..entry.clone() };
    v.apply(record_erase(&whole, place)).unwrap();
    assert_eq!(read_erase_entries(&v.view()), vec![entry.clone(), whole], "who, verb, when and what, oldest first");
    let stored = v.view().get(&erase_entry_key(&entry)).expect("the entry is a stored row").read::<EraseEntry>();
    assert_eq!(stored.map(|e| e.what), Some(Erased::Row(note)), "the stored row names what was erased");
    assert!(v.apply(record_erase(&entry, place)).is_err(), "the same erase is entered once");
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
    v.apply(record_erase(&made, place).and(record_erase(&of_them, place))).unwrap();
    v.apply(erase_person(&v.view(), eraser)).unwrap();
    let entries = read_erase_entries(&v.view());
    assert_eq!(entries.len(), 2, "both entries stay");
    assert!(!format!("{entries:?}").contains(&format!("{:?}", eraser.0)), "the erased person's id is nowhere in the entries");
    assert_eq!((entries[0].verb.clone(), entries[0].at, entries[0].what.clone()), (made.verb, made.at, made.what), "what and when stay");
    assert_eq!(entries[1].what, Erased::Person);
    assert!(erase_person(&v.view(), eraser).is_empty(), "a second erase writes nothing");
}
