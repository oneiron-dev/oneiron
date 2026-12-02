//! The ruling ERASE-WAIT (2 Dec 2026): an erase in a vault with two or more Owners is written to the vault's activity
//! log (who, what, when), where any Owner sees it.

use super::*;
use core_rows::store::{Draft, RowKey};

fn erase_of(row: RowKey, at: u64) -> EraseEntry {
    EraseEntry { by: person("owner1"), verb: Name::new("memory.erase"), at: Moment(at), what: Erased::Row(row) }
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
