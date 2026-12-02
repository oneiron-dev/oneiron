//! The vault's list of changes keeps every change (the read of the whole core before the fan-out, finding M27).

use super::*;

/// The door: a change of a value in an Owner's or a Grant's name, with its entry in the change's own commit. The
/// promise (draft.md chapter 2, "Unsafe switches and the list of changes", item 4): the list says every change. A
/// value set where no row stood, cleared, and set to the same value again is three entries: the second set from no
/// row replaces no entry, so the first relaxation and the Grant it was made under are still in the list.
#[test]
fn a_value_set_from_no_row_a_second_time_adds_an_entry_and_keeps_the_first() {
    let (store, mut w, keys) = marked();
    let mut change = |after: Option<Value>, under: Option<Id>| {
        let view = store.snapshot();
        let of = value_change(&view, &keys, &CAP, SettingPlace::Vault, after.as_ref()).unwrap();
        let moved = match after {
            Some(value) => set(&view, &keys, &CAP, SettingPlace::Vault, value),
            None => clear(&view, &keys, &CAP, SettingPlace::Vault),
        };
        apply(&mut w, record_change(&view, &keys, moved.unwrap(), &CAP, of, under).unwrap(), "a change with its entry");
    };
    change(Some(Value::Int(50)), Some(id("grant")));
    change(None, None);
    change(Some(Value::Int(50)), None);
    let listed: Vec<ChangeRow> = store.snapshot().scan(&TABLE_CHANGE, b"").into_iter().map(|(_, row)| row.read_in_form().unwrap()).collect();
    assert_eq!(listed.len(), 3, "{listed:?}");
    assert!(listed.iter().any(|entry| entry.under == Some(id("grant"))), "the first relaxation is still in the list: {listed:?}");
}
