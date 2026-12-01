//! Need G80, a Setting at a row: a key takes one value per row of a declared kind of its own pack (an account, a
//! room), and one per person at such a row. The rows here are of two made-up kinds.

use super::*;
use core_rows::act::FoldRule;
use core_rows::store::RowKey;
use std::collections::BTreeMap;

pub(super) const ACCOUNT: Name = Name::new("test.account");
pub(super) const ROOM: Name = Name::new("test.room");
pub(super) const KEEP: Name = Name::new("test.copy_keep");
pub(super) const ROW_CAP: Name = Name::new("test.row_cap");
pub(super) const ROW_GUARD: Name = Name::new("test.row_guard");
pub(super) const ROOM_HOST: Name = Name::new("test.room_host");

pub(super) fn row_keys() -> KeyTable {
    use PlaceKind::*;
    let mut all = decls();
    let keep = KeyDecl::new(KEEP, text("default"), text("none"), CompareRule::NotComparable);
    all.push((CORE, keep.at(&[Vault, Project, Person, Machine, Row, PersonAtRow]).rows_of(&[ACCOUNT])));
    all.push((CORE, KeyDecl::new(ROW_CAP, Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter).at(&[Vault, Row]).rows_of(&[ACCOUNT])));
    all.push((CORE, KeyDecl::new(ROW_GUARD, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).at(&[Vault, Row]).rows_of(&[ACCOUNT]).risky()));
    all.push((CORE, KeyDecl::new(ROOM_HOST, text("nobody"), text("nobody"), CompareRule::NotComparable).at(&[Row]).rows_of(&[ROOM])));
    KeyTable::build(all).expect("the keys at a row hold together")
}

pub(super) fn opened_with_rows() -> (Store, WriteHandle, KeyTable) {
    let (store, mut w) = Store::open_in_memory();
    let keys = row_keys();
    apply(&mut w, first_commit(&keys), "first commit");
    (store, w, keys)
}

pub(super) fn key_of(kind: &Name, name: &str) -> RowKey {
    RowKey::new(kind.clone(), name.as_bytes().to_vec())
}

/// A pack's row of `kind` under the key `name` of the kind's table.
pub(super) fn make_row(w: &mut WriteHandle, kind: &Name, table: &Name, name: &str) {
    let draft = Draft::new(key_of(table, name), kind.clone(), Place::whole_world(id("world")), b"a pack's row".to_vec());
    apply(w, Batch::new().put(draft), "a pack's row");
}

/// The signed act that made each row of these tests: the rows stand for rows of a kind that travels as signed acts.
pub(super) fn made() -> Id {
    id("the act that made the row")
}

/// The place at a row, as the Gate makes it: from the row its view holds now and the act that made it.
pub(super) fn standing(store: &Store, kind: &Name, name: &str) -> Option<RowPlace> {
    let key = key_of(kind, name);
    row_place(kind, &key, store.snapshot().get(&key).as_ref(), Some(&made()))
}

/// A signed write at the account `name`, as the act that names the row and its making.
pub(super) fn at_account(act_name: &str, name: &str, write: SlotWrite) -> core_rows::act::ActParts {
    let named = RowWrite::naming(&ACCOUNT, &key_of(&ACCOUNT, name), &made(), write).expect("the write is at the account");
    parts(act_name, ACT_SET_AT_ROW, named.encode())
}

pub(super) fn reader(row: Option<RowPlace>) -> ReadAt {
    ReadAt { chain: chain(&[(0, "p")]), person: Some(id("agent")), machine: Some(id("m")), item: None, row }
}

/// The promise: the chain's order with a row. On a key with no order the narrowest value decides: a person's own
/// value at the row, then the row's, then a machine's, a person's, the project's and the vault's. On a key with an
/// order the row's value meets the values above it and only tightens.
#[test]
fn the_chain_with_a_row_reads_a_persons_value_at_the_row_then_the_rows_then_the_wider_places() {
    let (store, mut w, keys) = opened_with_rows();
    make_row(&mut w, &ACCOUNT, &ACCOUNT, "a");
    let account = standing(&store, &ACCOUNT, "a").expect("the account stands");
    let keep = keys.get(&KEEP).unwrap();
    let (at_row, mine_at_row) = (account.slot(keep, None).unwrap(), account.slot(keep, Some(id("agent"))).unwrap());
    let narrowest_first = [
        (mine_at_row, "mine at the account"),
        (at_row, "the account's"),
        (SettingPlace::Machine(id("m")), "the machine's"),
        (SettingPlace::Person(id("agent")), "mine"),
        (project("p"), "the project's"),
        (SettingPlace::Vault, "the vault's"),
    ];
    for (place, value) in narrowest_first {
        set_now(&store, &mut w, &keys, &KEEP, place, text(value));
    }
    for (place, value) in narrowest_first {
        let in_force = read(&store, &keys, &KEEP, &reader(Some(account.clone())));
        assert_eq!((in_force.value, in_force.source), (text(value), Source::Row(place)));
        apply(&mut w, clear(&store.snapshot(), &keys, &KEEP, place).unwrap(), "a clear");
    }
    assert_eq!(read(&store, &keys, &KEEP, &reader(Some(account.clone()))).source, Source::Default);
    // Another person at the same row reads the row's value, never the first person's.
    set_now(&store, &mut w, &keys, &KEEP, at_row, text("the account's"));
    set_now(&store, &mut w, &keys, &KEEP, mine_at_row, text("mine at the account"));
    let other = ReadAt { person: Some(id("someone else")), ..reader(Some(account.clone())) };
    assert_eq!(read(&store, &keys, &KEEP, &other).value, text("the account's"));
    // With an order: the row's value meets the vault's, and a wider one at the row loosens nothing.
    let cap_at_row = account.slot(keys.get(&ROW_CAP).unwrap(), None).unwrap();
    set_now(&store, &mut w, &keys, &ROW_CAP, SettingPlace::Vault, Value::Int(8));
    set_now(&store, &mut w, &keys, &ROW_CAP, cap_at_row, Value::Int(4));
    let tighter = read(&store, &keys, &ROW_CAP, &reader(Some(account.clone())));
    assert_eq!((tighter.value, tighter.source), (Value::Int(4), Source::Row(cap_at_row)));
    set_now(&store, &mut w, &keys, &ROW_CAP, cap_at_row, Value::Int(20));
    assert_eq!(read(&store, &keys, &ROW_CAP, &reader(Some(account))).value, Value::Int(8));
}

/// The promise: two rows of one kind hold two values, and a read for no row reads neither.
#[test]
fn two_rows_of_one_kind_hold_two_values() {
    let (store, mut w, keys) = opened_with_rows();
    let cap = keys.get(&ROW_CAP).unwrap();
    let mut rows = Vec::new();
    for (name, value) in [("a", 3), ("b", 6)] {
        make_row(&mut w, &ACCOUNT, &ACCOUNT, name);
        let row = standing(&store, &ACCOUNT, name).expect("the account stands");
        set_now(&store, &mut w, &keys, &ROW_CAP, row.slot(cap, None).unwrap(), Value::Int(value));
        rows.push((row, value));
    }
    for (row, value) in rows {
        assert_eq!(read(&store, &keys, &ROW_CAP, &reader(Some(row))).value, Value::Int(value));
    }
    assert_eq!(read(&store, &keys, &ROW_CAP, &reader(None)).value, Value::Int(10), "no row named: the default");
}

/// The door: the place at a row of a kind the key did not declare is refused (`RowPlace::slot`), and so is a person's
/// place where the key takes none. `set` cannot tell one row's id from another's, so a value put straight at such a
/// place is stored: it is read by no read, and it is named with the row's values, so it ends with the row. A
/// declaration that says a place at a row and no kind, or a kind and no place, does not enter the table of keys.
#[test]
fn a_value_put_at_a_row_of_a_kind_the_key_did_not_declare_is_read_by_no_read_and_ends_with_the_row() {
    let (store, mut w, keys) = opened_with_rows();
    make_row(&mut w, &ROOM, &ROOM, "lobby");
    make_row(&mut w, &ACCOUNT, &ACCOUNT, "a");
    let (room, account) = (standing(&store, &ROOM, "lobby").unwrap(), standing(&store, &ACCOUNT, "a").unwrap());
    let cap = keys.get(&ROW_CAP).unwrap();
    let refused = room.slot(cap, None).unwrap_err();
    assert_eq!(refused.word, words::PLACE_NOT_ADMITTED);
    assert!(refused.to_string().contains("test.room") && refused.to_string().contains("test.account"), "{refused}");
    assert_eq!(account.slot(cap, Some(id("agent"))).unwrap_err().word, words::PLACE_NOT_ADMITTED, "the cap takes no value per person");
    assert_eq!(account.slot(keys.get(&CAP).unwrap(), None).unwrap_err().word, words::PLACE_NOT_ADMITTED, "a key at no row");
    // The room's place, reached through a key that does declare rooms, holds no value of the cap for any read.
    let room_slot = room.slot(keys.get(&ROOM_HOST).unwrap(), None).unwrap();
    set_now(&store, &mut w, &keys, &ROW_CAP, room_slot, Value::Int(1));
    assert_eq!(read(&store, &keys, &ROW_CAP, &reader(Some(room))).value, Value::Int(10));
    assert_eq!(values_at_row(&store.snapshot(), &ROOM, &key_of(&ROOM, "lobby"), Some(&made())), vec![SlotId { key: ROW_CAP, place: room_slot }]);
    let cap_decl = || KeyDecl::new(ROW_CAP, Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter);
    for half_said in [cap_decl().at(&[PlaceKind::Vault, PlaceKind::Row]), cap_decl().rows_of(&[ACCOUNT])] {
        assert_eq!(KeyTable::build(vec![(CORE, half_said)]).unwrap_err().word, words::DECLARATION_INVALID);
    }
}

/// The promise: a value at a row ends with its row. Once the row is removed, or the key holds a row of another kind,
/// the Gate is given no place, so no value is in force there; `values_at_row` names what the removing commit clears,
/// so a row made again under the same key starts with no value.
#[test]
fn a_value_at_a_row_ends_with_its_row() {
    let (store, mut w, keys) = opened_with_rows();
    make_row(&mut w, &ACCOUNT, &ACCOUNT, "a");
    let account = standing(&store, &ACCOUNT, "a").unwrap();
    let (cap, keep) = (keys.get(&ROW_CAP).unwrap(), keys.get(&KEEP).unwrap());
    let (cap_slot, keep_slot) = (account.slot(cap, None).unwrap(), account.slot(keep, Some(id("agent"))).unwrap());
    set_now(&store, &mut w, &keys, &ROW_CAP, cap_slot, Value::Int(3));
    set_now(&store, &mut w, &keys, &KEEP, keep_slot, text("mine at the account"));
    let named = |store: &Store| values_at_row(&store.snapshot(), &ACCOUNT, &key_of(&ACCOUNT, "a"), Some(&made())).into_iter().collect::<BTreeSet<SlotId>>();
    let while_it_stands = named(&store);
    assert_eq!(while_it_stands, BTreeSet::from([SlotId { key: ROW_CAP, place: cap_slot }, SlotId { key: KEEP, place: keep_slot }]));
    // The row is removed: the Gate's view holds none, so there is no place to read at.
    apply(&mut w, Batch::new().delete(key_of(&ACCOUNT, "a")), "the account is removed");
    assert_eq!(standing(&store, &ACCOUNT, "a"), None);
    // The removing commit, and any commit after it, is still told what the row left: by the row's kind and key alone.
    let left = named(&store);
    assert_eq!(left, while_it_stands);
    assert_eq!(read(&store, &keys, &ROW_CAP, &reader(standing(&store, &ACCOUNT, "a"))).value, Value::Int(10));
    // A row of another kind under the same key is no row of the declared kind.
    make_row(&mut w, &ROOM, &ACCOUNT, "a");
    assert_eq!(standing(&store, &ACCOUNT, "a"), None);
    // The removing commit clears what was left; the account made again reads the default and not the old value.
    for slot in left {
        apply(&mut w, clear(&store.snapshot(), &keys, &slot.key, slot.place).unwrap(), "cleared with its row");
    }
    make_row(&mut w, &ACCOUNT, &ACCOUNT, "a");
    let again = standing(&store, &ACCOUNT, "a").expect("the account stands again");
    assert_eq!(again, account, "the same row key and the same making are the same place");
    let key = key_of(&ACCOUNT, "a");
    let made_again = row_place(&ACCOUNT, &key, store.snapshot().get(&key).as_ref(), Some(&id("the act that made it again")));
    assert_ne!(made_again, Some(account.clone()), "a row made again by another act is another place");
    assert_eq!(read(&store, &keys, &ROW_CAP, &reader(Some(again.clone()))).value, Value::Int(10));
    assert!(named(&store).is_empty());
}

/// The promise: the mark and the compare rule hold at a row as at any place. A risky key at a row is changed only by
/// the Owner or under a Grant of the Owner's that names it; two acts at a row that did not see each other meet at
/// the stricter in either order (SG-1); a person's own value at a row is that person's own row.
#[test]
fn a_risky_key_at_a_row_is_changed_only_by_the_owner_or_under_a_grant_that_names_it() {
    let (store, mut w, keys) = opened_with_rows();
    make_row(&mut w, &ACCOUNT, &ACCOUNT, "a");
    let account = standing(&store, &ACCOUNT, "a").unwrap();
    let guard_slot = account.slot(keys.get(&ROW_GUARD).unwrap(), None).unwrap();
    let (proofs, none_before) = (owner_proofs(), BTreeSet::new());
    let names_guard = [OwnerGrant { grant: id("grant for the guard at a row"), keys: vec![ROW_GUARD] }];
    // The Gate proved the account: it stood at the act's parents and its signer reached it.
    let (proved, no_rows) = (BTreeMap::from([(row_place_id(&ACCOUNT, &key_of(&ACCOUNT, "a"), Some(&made())), ACCOUNT)]), BTreeMap::new());
    let owner = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &proved, rootings_batch: false };
    let holder = SettingHanded { signer_is_owner: false, ..owner };
    let under_grant = SettingHanded { signer_is_owner: false, owner_grants: &names_guard, ..owner };
    let off = at_account("the guard off at the account", "a", SlotWrite::set(ROW_GUARD, guard_slot, &Value::Bool(false), vec![]));
    let slot = SlotId { key: ROW_GUARD, place: guard_slot };
    let folded_by = |handed: &SettingHanded<'_>| {
        let mut part = SettingPart::new();
        SettingFold.fold_act(&mut part, &off, handed).unwrap();
        part.read(&slot, &keys, &SlotRead::NoRow).unwrap()
    };
    assert_eq!(folded_by(&holder), (SlotRead::NoRow, SlotStanding::Pending), "a proposal: it changes nothing");
    assert_eq!(folded_by(&owner), (SlotRead::Value(Value::Bool(false)), SlotStanding::Settled));
    assert_eq!(folded_by(&under_grant), (SlotRead::Value(Value::Bool(false)), SlotStanding::Settled));
    // The door (the second reading, slot.rs:637): the fold reads no row of a pack, so a write at a row the Gate did not
    // prove is not held and counts for nothing, the Owner's included; so with one at a row of a kind the key did not declare.
    let a_room_there = BTreeMap::from([(row_place_id(&ACCOUNT, &key_of(&ACCOUNT, "a"), Some(&made())), ROOM)]);
    for rows in [&no_rows, &a_room_there] {
        assert_eq!(folded_by(&SettingHanded { rows, ..owner }), (SlotRead::NoRow, SlotStanding::Empty));
    }
    // With no root the same verdict, from the key's mark alone: the place is no part of it.
    let mark = mark_in_force(&store.snapshot(), &keys, &ROW_GUARD).unwrap();
    assert_eq!(may_change(&ROW_GUARD, mark, &Caller { is_owner: false, owner_grants: &[] }).unwrap_err().word, words::RISKY_NEEDS_OWNER);
    assert_eq!(may_change(&ROW_GUARD, mark, &Caller { is_owner: false, owner_grants: &names_guard }).unwrap(), MayChange::UnderOwnerGrant(names_guard[0].grant));
    // The compare rule at a row: two caps that did not see each other meet at the smaller, in either order.
    let cap_slot = account.slot(keys.get(&ROW_CAP).unwrap(), None).unwrap();
    let cap = |name: &str, value: i64| at_account(name, "a", SlotWrite::set(ROW_CAP, cap_slot, &Value::Int(value), vec![]));
    let (five, three) = (cap("five", 5), cap("three", 3));
    for order in [[&five, &three], [&three, &five]] {
        let mut part = SettingPart::new();
        order.iter().for_each(|a| SettingFold.fold_act(&mut part, a, &owner).unwrap());
        // The fold with no fact of a row counts none of it.
        let mut unproved_row = SettingPart::new();
        fold(&mut unproved_row, &act("five", vec![SlotWrite::set(ROW_CAP, cap_slot, &Value::Int(5), vec![])]), &proofs, &keys).unwrap();
        let nothing_counts = |part: &SettingPart| assert_eq!(part.read(&SlotId { key: ROW_CAP, place: cap_slot }, &keys, &SlotRead::NoRow).unwrap().0, SlotRead::NoRow);
        nothing_counts(&unproved_row);
        // Nor is there an act for a recount with live proofs to raise: the fold held none.
        assert_eq!(recount(&mut unproved_row, &id("five"), &proofs, &keys).unwrap_err().word, words::ACT_NOT_HELD);
        let read = part.read(&SlotId { key: ROW_CAP, place: cap_slot }, &keys, &SlotRead::NoRow).unwrap();
        assert_eq!(read, (SlotRead::Value(Value::Int(3)), SlotStanding::Settled));
    }
    // A person's own value at the row is their own row; the row's value is nobody's.
    let mine = SlotRef::Value { key: KEEP, place: account.slot(keys.get(&KEEP).unwrap(), Some(id("agent"))).unwrap() };
    assert_eq!(relation(&Actor::Person(id("agent")), &mine, &Kin::default()), RowRelation::Own);
    assert_eq!(relation(&Actor::Person(id("someone else")), &mine, &Kin::default()), RowRelation::Other);
    let the_rows = SlotRef::Value { key: ROW_CAP, place: cap_slot };
    assert_eq!(relation(&Actor::Person(id("agent")), &the_rows, &Kin::default()), RowRelation::Other);
}

/// The door: the two places at a row have a stored form. A row's key gives back its slot; a signed write and the
/// folded part that holds it read back as written; a value row at an older place keeps its key.
#[test]
fn a_place_at_a_row_reads_back_from_a_rows_key_a_signed_write_and_the_folded_part() {
    use core_rows::form::{decode, encode};
    let (store, mut w, keys) = opened_with_rows();
    make_row(&mut w, &ACCOUNT, &ACCOUNT, "a");
    let account = standing(&store, &ACCOUNT, "a").unwrap();
    let keep = keys.get(&KEEP).unwrap();
    let places = [account.slot(keep, None).unwrap(), account.slot(keep, Some(id("agent"))).unwrap()];
    assert_eq!(places.map(|p| p.kind()), [PlaceKind::Row, PlaceKind::PersonAtRow]);
    let mut part = SettingPart::new();
    let (proofs, none_before) = (owner_proofs(), BTreeSet::new());
    let proved = BTreeMap::from([(row_place_id(&ACCOUNT, &key_of(&ACCOUNT, "a"), Some(&made())), ACCOUNT)]);
    let handed = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &proved, rootings_batch: false };
    for (n, place) in places.into_iter().enumerate() {
        assert_eq!(slot_of_row_key(&value_row_key(&KEEP, &place)), Some(SlotId { key: KEEP, place }));
        assert_eq!(place.location(id("world")), core_rows::scope::Location::Vault);
        let write = act(&format!("write {n}"), vec![SlotWrite::set(KEEP, place, &text("kept"), vec![])]);
        assert_eq!(SettingActPayload::decode(&write.payload).unwrap().writes[0].place, place);
        SettingFold.fold_act(&mut part, &at_account(&format!("write {n}"), "a", SlotWrite::set(KEEP, place, &text("kept"), vec![])), &handed).unwrap();
    }
    assert_eq!(decode::<SettingPart>(&encode(&part).unwrap()).unwrap(), part);
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "projection");
    assert_eq!(read(&store, &keys, &KEEP, &reader(Some(account))).value, text("kept"), "the fold's view is read at the row");
    let older = value_row_key(&CAP, &SettingPlace::Person(id("agent")));
    assert_eq!(older.key[CAP.as_str().len() + 1], 2, "a person's row keeps its tag");
}

/// The door (the second reading of the mend, slot.rs:732): a recount lowers what a write at a row counts for and never
/// raises it. The fold counted it with the row the Gate proved; a recount's proofs prove no row.
#[test]
fn a_recount_lowers_a_write_at_a_row_when_its_proof_ends_and_never_raises_it() {
    let keys = row_keys();
    let row = row_place_id(&ACCOUNT, &key_of(&ACCOUNT, "a"), Some(&made()));
    let slot = SlotId { key: ROW_CAP, place: SettingPlace::Row(row) };
    let (proofs, none_before, proved) = (owner_proofs(), BTreeSet::new(), BTreeMap::from([(row, ACCOUNT)]));
    let owner = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &proved, rootings_batch: false };
    let mut part = SettingPart::new();
    for (name, value) in [("five", 5), ("three", 3)] {
        SettingFold.fold_act(&mut part, &at_account(name, "a", SlotWrite::set(ROW_CAP, slot.place, &Value::Int(value), vec![])), &owner).unwrap();
    }
    let read = |part: &SettingPart| part.read(&slot, &keys, &SlotRead::NoRow).unwrap();
    assert_eq!(read(&part), (SlotRead::Value(Value::Int(3)), SlotStanding::Settled));
    // The power of the act that wrote 3 ends: it counts for nothing, and the 5 written beside it stands.
    recount(&mut part, &id("three"), &ActProofs { power_live: false, ..owner_proofs() }, &keys).unwrap();
    assert_eq!(read(&part), (SlotRead::Value(Value::Int(5)), SlotStanding::Pending));
    // Proofs that are live again prove no row: they do not bring it back.
    recount(&mut part, &id("three"), &proofs, &keys).unwrap();
    assert_eq!(read(&part), (SlotRead::Value(Value::Int(5)), SlotStanding::Pending));
}
