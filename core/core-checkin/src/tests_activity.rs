//! The ruling ERASE-WAIT (2 Dec 2026): an erase in a vault with two or more Owners is written to the vault's activity
//! log (who, what, when), where any Owner sees it.

use super::*;
use core_decls::grant::Holder;
use core_rows::store::RowKey;

fn erase_of(row: RowKey, at: u64) -> EraseEntry {
    EraseEntry { by: Holder::person(person("owner1")), verb: Name::new("memory.erase"), at: Moment(at), what: Erased::Row(row) }
}

#[test]
fn an_erased_persons_id_is_nowhere_in_the_erase_entries_and_their_entries_stay() {
    let mut v = Vault::new();
    let place = project_place("vault");
    let eraser = person("owner2");
    let made = EraseEntry { by: Holder::person(eraser), ..erase_of(RowKey::new(Name::new("memory.record"), b"note-1".to_vec()), 10) };
    let of_them = erase_of(RowKey::by_id(Name::new("people.person"), eraser.0), 20);
    let first = record_erase(&made, id("erase-1"), None, place);
    v.apply(first.and(record_erase(&of_them, id("erase-2"), None, place))).unwrap();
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

#[test]
fn erase_entries_at_one_moment_are_ordered_by_key_after_earlier_entries() {
    let mut v = Vault::new();
    let place = project_place("vault");
    let entry = |n, at| erase_of(RowKey::new(Name::new("memory.record"), vec![n]), at);
    let (first, second, earlier) = (entry(1, 20), entry(2, 20), entry(3, 10));
    let (a, b) = (id("erase-a"), id("erase-b"));
    let (low, high) = if erase_entry_key(a).key < erase_entry_key(b).key { (a, b) } else { (b, a) };
    v.apply(record_erase(&second, high, None, place)).unwrap();
    v.apply(record_erase(&first, low, None, place)).unwrap();
    v.apply(record_erase(&earlier, id("erase-c"), None, place)).unwrap();
    assert_eq!(read_erase_entries(&v.view()), [earlier, first, second]);
}
