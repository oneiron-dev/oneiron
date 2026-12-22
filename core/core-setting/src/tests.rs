//! Tests of Setting: the invariants of step 3, 1.7 by id, and each move.

use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::{Axis, Moment, Place};
use core_scope::ParentChain;
use core_rows::store::{Batch, Change, Draft, Stamp, View, Want};
use core_store::{Store, WriteHandle};
use std::collections::BTreeSet;

mod accepted_keys;
mod body_read;
mod deep_value;
mod list_of_changes;
mod member;
mod projection_at_open;
mod rooting_batch;
mod row_act;
mod row_making;
mod row_place;
mod one_judge;
mod parallel_proposal;
mod row_unsigned;
mod supplied_rule;
mod signed_line;
mod unreadable_standing;

const P: Purpose = Purpose::new("test.setting");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

const CORE: Name = Name::new("core");
const GRANT: Name = Name::new("grant");
const CAP: Name = Name::new("test.cap");
const WAIT: Name = Name::new("test.wait");
const SWITCH: Name = Name::new("test.switch");
const MODEL: Name = Name::new("test.model");
const ROLES: Name = Name::new("grant.role_scope");
const RESIDENCE: Name = Name::new("test.residence");
const PATHS: Name = Name::new("test.paths");
const JOB: Name = Name::new("test.job.poll");
const WAITS: Name = Name::new("run.wait.setting");

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}
fn list(xs: &[&str]) -> Value {
    Value::List(xs.iter().map(|x| text(x)).collect())
}
fn roles(entries: &[(&str, &[&str])]) -> Value {
    Value::Map(entries.iter().map(|(r, ps)| (r.to_string(), list(ps))).collect())
}

fn decls() -> Vec<(Name, KeyDecl)> {
    use PlaceKind::*;
    vec![
        (
            CORE,
            KeyDecl::new(CAP, Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter)
                .at(&[Vault, Project, Person, Machine])
                .refuses_work(WorkBound::Cap, Some(Carrier::Loss(Loss::MoneyLeaving)))
                .on_change(ChangeHook { jobs_armed_again: vec![JOB], waits_cleared: vec![WAITS] }),
        ),
        (CORE, KeyDecl::new(WAIT, Value::Int(60), Value::Int(i64::MAX), CompareRule::LargerIsStricter).at(&[Vault, Project])),
        (CORE, KeyDecl::new(SWITCH, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter).at(&[Vault, Project, Person])),
        (CORE, KeyDecl::new(MODEL, text("local"), text("none"), CompareRule::NotComparable).at(&[Vault, Project])),
        (
            GRANT,
            KeyDecl::new(ROLES, roles(&[("admin", &["read", "write"]), ("guest", &["read"])]), roles(&[]), CompareRule::SubsetPerEntryIsStricter),
        ),
        (CORE, KeyDecl::new(RESIDENCE, text("full"), text("none"), CompareRule::NotComparable).at(&[Machine]).sync(Sync::Install)),
        (CORE, KeyDecl::new(PATHS, list(&["a", "b"]), list(&[]), CompareRule::SubsetIsStricter).restore(Restore::Content)),
    ]
}

/// The table of keys of a later build: the test keys and `more`.
fn build_adding(more: Vec<KeyDecl>) -> KeyTable {
    KeyTable::build(decls().into_iter().chain(more.into_iter().map(|decl| (CORE, decl))).collect::<Vec<_>>()).expect("the keys hold together")
}

fn table() -> KeyTable {
    KeyTable::build(decls()).expect("the test keys hold together")
}

fn stamp(basis: &str) -> Stamp {
    Stamp { who: id("owner"), when: Moment(1), basis: id(basis), machine: id("this machine") }
}

fn apply(w: &mut WriteHandle, batch: Batch, basis: &str) {
    w.apply(Change::from_batch(batch, &stamp(basis))).expect("the batch lands");
}

/// A store after the first commit, with the table of keys.
fn opened() -> (Store, WriteHandle, KeyTable) {
    let (store, mut w) = Store::open_in_memory();
    let keys = table();
    apply(&mut w, first_commit(&keys), "first commit");
    (store, w, keys)
}

fn project(p: &str) -> SettingPlace {
    SettingPlace::Project(id(p))
}

fn chain(links: &[(u32, &str)]) -> ParentChain {
    let whole = Place::whole_world(id("world"));
    ParentChain { ancestors: links.iter().map(|(d, p)| (*d, Place { project: Axis::One(id(p)), ..whole })).collect() }
}

fn at(links: &[(u32, &str)]) -> ReadAt {
    ReadAt { chain: chain(links), ..ReadAt::vault() }
}

fn read(store: &Store, keys: &KeyTable, key: &Name, at: &ReadAt) -> InForce {
    value_in_force(&store.snapshot(), keys, key, at).expect("a declared key reads")
}

fn set_now(store: &Store, w: &mut WriteHandle, keys: &KeyTable, key: &Name, place: SettingPlace, value: Value) {
    let batch = set(&store.snapshot(), keys, key, place, value).expect("the set is well formed");
    apply(w, batch, "a set");
}

// --- the form of the notion --------------------------------------------------------------------

#[test]
fn the_slot_life_has_no_faults() {
    assert!(SLOT_LIFE.faults(INVARIANTS).is_empty(), "{:?}", SLOT_LIFE.faults(INVARIANTS));
    assert!(!SLOT_LIFE.allows(SlotStanding::Empty, SlotMove::ArriveConcurrent));
    assert!(SLOT_LIFE.go(SlotStanding::Settled, SlotMove::ReplaceSeen, SlotStanding::Conflict).is_err());
}

#[test]
fn words_kinds_and_act_kinds_are_setting_names() {
    let setting = Name::new("setting");
    let all = words();
    assert!(all.iter().all(|w| w.is_under(&setting)));
    let distinct: std::collections::BTreeSet<_> = all.iter().collect();
    assert_eq!(distinct.len(), all.len());
    assert!(ACT_KINDS.iter().all(|k| k.is_under(&setting)));
    let ks = kinds();
    assert!(ks.iter().all(|k| k.name.is_under(&setting) && k.table.is_under(&setting)));
    let value_kinds: Vec<_> = ks.iter().filter(|k| k.table == TABLE_VALUE).collect();
    assert_eq!(value_kinds.len(), 2, "one kind of value row per restore class");
    assert!(value_kinds.iter().all(|k| !k.travels()), "value rows are a view of the fold");
}

// --- the declaration of a key and the table of keys -------------------------------------------

#[test]
fn a_default_that_refuses_work_without_a_carrier_is_refused() {
    let cap = || KeyDecl::new(CAP, Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter);
    let err = KeyTable::build(vec![(CORE, cap().refuses_work(WorkBound::Count, None))]).unwrap_err();
    assert_eq!(err.word, words::DEFAULT_WITHOUT_CARRIER);
    let empty_words = Carrier::OwnerWords { words: " ".into(), said_on: "2026-11-28".into() };
    let err = KeyTable::build(vec![(CORE, cap().refuses_work(WorkBound::Expiry, Some(empty_words)))]).unwrap_err();
    assert_eq!(err.word, words::DEFAULT_WITHOUT_CARRIER);
    let page = Carrier::AcceptedPage { page: "ARCH-0085".into(), anchor: "6.3".into() };
    assert!(KeyTable::build(vec![(CORE, cap().refuses_work(WorkBound::Cap, Some(page)))]).is_ok());
}

#[test]
fn a_key_declared_twice_is_refused_naming_both_owners() {
    let cap = KeyDecl::new(CAP, Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter);
    let err = KeyTable::build(vec![(CORE, cap.clone()), (GRANT, cap)]).unwrap_err();
    assert_eq!(err.word, words::DECLARED_TWICE);
    assert!(err.why.contains("core") && err.why.contains("grant"));
}

#[test]
fn a_declaration_that_does_not_hold_together_is_refused() {
    let wider_strictest = KeyDecl::new(CAP, Value::Int(10), Value::Int(50), CompareRule::SmallerIsStricter);
    let rule_on_wrong_type = KeyDecl::new(CAP, text("x"), text("y"), CompareRule::LargerIsStricter);
    let no_place = KeyDecl::new(CAP, Value::Int(1), Value::Int(0), CompareRule::SmallerIsStricter).at(&[]);
    let bad_shape = KeyDecl::new(ROLES, Value::Map([("admin".to_string(), Value::Int(1))].into()), roles(&[]), CompareRule::SubsetPerEntryIsStricter);
    let mixed = KeyDecl { strictest: Value::Bool(false), ..KeyDecl::new(MODEL, text("a"), text("b"), CompareRule::NotComparable) };
    for decl in [wider_strictest, rule_on_wrong_type, no_place, bad_shape, mixed] {
        assert_eq!(KeyTable::build(vec![(CORE, decl)]).unwrap_err().word, words::DECLARATION_INVALID);
    }
}

#[test]
fn a_declaration_is_data_that_a_pack_holds() {
    // A pack holds its declaration in the stored form, version 1 (fields by name), so a key that gains the mark reads back.
    for decl in decls().into_iter().map(|(_, d)| d).chain([confirmation_key()]) {
        let bytes = core_rows::form::encode(&decl).unwrap();
        assert_eq!(core_rows::form::decode::<KeyDecl>(&bytes).unwrap(), decl);
    }
}

// --- the rows -----------------------------------------------------------------------------------

#[test]
fn the_first_commit_writes_one_row_per_key() {
    let (store, mut w, keys) = opened();
    let view = store.snapshot();
    assert_eq!(view.scan(&TABLE_DEFAULT, b"").len(), keys.len());
    let accepted: AcceptedKeys = view.get(&accepted_row_key()).unwrap().read().unwrap();
    assert_eq!(accepted.keys.len(), keys.len());
    assert!(view.scan(&TABLE_VALUE, b"").is_empty(), "no value row: every key reads its default");
    // The first commit lands on an empty store only.
    let again = w.apply(Change::from_batch(first_commit(&keys), &stamp("again"))).unwrap_err();
    assert_eq!(again.word, core_rows::store::words::STALE);
}

#[test]
fn set_refuses_an_unknown_key_a_place_not_admitted_and_a_wrong_type() {
    let (store, _w, keys) = opened();
    let v = store.snapshot();
    assert_eq!(set(&v, &keys, &Name::new("test.nothing"), SettingPlace::Vault, Value::Int(1)).unwrap_err().word, words::UNKNOWN_KEY);
    assert_eq!(set(&v, &keys, &WAIT, SettingPlace::Person(id("p")), Value::Int(1)).unwrap_err().word, words::PLACE_NOT_ADMITTED);
    assert_eq!(set(&v, &keys, &CAP, SettingPlace::Vault, Value::Bool(true)).unwrap_err().word, words::WRONG_TYPE);
    assert_eq!(clear(&v, &keys, &RESIDENCE, SettingPlace::Vault).unwrap_err().word, words::PLACE_NOT_ADMITTED);
    let shape = Value::Map([("admin".to_string(), Value::Int(3))].into());
    assert_eq!(set(&v, &keys, &ROLES, SettingPlace::Vault, shape).unwrap_err().word, words::WRONG_TYPE);
}

#[test]
fn a_value_row_takes_the_kind_of_its_restore_class() {
    let (store, mut w, keys) = opened();
    set_now(&store, &mut w, &keys, &PATHS, SettingPlace::Vault, list(&["a"]));
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(3));
    let v = store.snapshot();
    assert_eq!(v.get(&value_row_key(&PATHS, &SettingPlace::Vault)).unwrap().kind, KIND_VALUE_CONTENT);
    assert_eq!(v.get(&value_row_key(&CAP, &SettingPlace::Vault)).unwrap().kind, KIND_VALUE);
}

#[test]
fn a_new_key_in_a_build_gets_its_default_and_a_lost_one_is_not_written_again() {
    let (store, mut w, _old) = opened();
    let later = Name::new("test.later");
    let mut with_new = decls();
    with_new.push((CORE, KeyDecl::new(later.clone(), Value::Int(4), Value::Int(0), CompareRule::SmallerIsStricter)));
    let keys = KeyTable::build(with_new).unwrap();
    // A default the vault accepted is lost.
    apply(&mut w, Batch::new().delete(default_row_key(&CAP)), "loss");
    let batch = keys_new_in_build(&store.snapshot(), &keys).unwrap();
    let defaults_written: Vec<_> = batch
        .wants
        .iter()
        .filter_map(|want| if let Want::Put(d) = want { (d.key.table == TABLE_DEFAULT).then_some(d.key.clone()) } else { None })
        .collect();
    assert_eq!(defaults_written, vec![default_row_key(&later)], "only the new key; the lost default stays lost");
    apply(&mut w, batch, "open under the new build");
    assert_eq!(read(&store, &keys, &later, &ReadAt::vault()).value, Value::Int(4));
    assert!(keys_new_in_build(&store.snapshot(), &keys).unwrap().is_empty(), "nothing new the second time");
    // With the list itself lost nothing is written from the build.
    apply(&mut w, Batch::new().delete(accepted_row_key()), "list lost");
    assert_eq!(keys_new_in_build(&store.snapshot(), &keys).unwrap_err().word, words::ACCEPTED_LIST_LOST);
}

#[test]
fn a_pack_installed_while_the_vault_runs_brings_values_and_no_new_key() {
    let keys = table();
    let (_, cap) = decls().remove(0);
    assert!(check_pack_install(&keys, std::slice::from_ref(&cap), &[(CAP, Value::Int(5))]).is_ok());
    let new_key = KeyDecl::new(Name::new("mail.digest.every"), Value::Int(60), Value::Int(i64::MAX), CompareRule::LargerIsStricter);
    assert_eq!(check_pack_install(&keys, &[new_key], &[]).unwrap_err().word, words::NEW_KEY_WHILE_RUNNING);
    assert_eq!(
        check_pack_install(&keys, &[], &[(Name::new("mail.digest.every"), Value::Int(5))]).unwrap_err().word,
        words::NEW_KEY_WHILE_RUNNING
    );
    let changed = KeyDecl { default: Value::Int(99), ..cap };
    assert_eq!(check_pack_install(&keys, &[changed], &[]).unwrap_err().word, words::DECLARATION_INVALID);
    assert_eq!(check_pack_install(&keys, &[], &[(CAP, text("x"))]).unwrap_err().word, words::WRONG_TYPE);
}

#[test]
fn a_feed_entry_names_the_slot_that_changed() {
    let (store, mut w, keys) = opened();
    let after = store.snapshot().seq();
    set_now(&store, &mut w, &keys, &CAP, project("a"), Value::Int(3));
    let entry = store.feed_since(after).pop().unwrap();
    assert_eq!(slot_of_row_key(&entry.key), Some(SlotId { key: CAP, place: project("a") }));
    assert_eq!(slot_of_row_key(&default_row_key(&CAP)), None);
}

// --- the value in force (SG-2, SG-3) ---------------------------------------------------------

#[test]
fn sg_2_a_missing_row_reads_as_the_accepted_default_at_the_vault() {
    let (store, _w, keys) = opened();
    let v = read(&store, &keys, &CAP, &ReadAt::vault());
    assert_eq!((v.value, v.source), (Value::Int(10), Source::Default));
    assert_eq!(read(&store, &keys, &MODEL, &at(&[(0, "p")])).value, text("local"));
}

#[test]
fn sg_2_a_missing_row_below_the_vault_is_no_bound_of_its_own() {
    let (store, mut w, keys) = opened();
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(8));
    let v = read(&store, &keys, &CAP, &at(&[(0, "p"), (1, "a")]));
    assert_eq!((v.value, v.source), (Value::Int(8), Source::Row(SettingPlace::Vault)));
}

#[test]
fn sg_2_a_row_that_cannot_be_read_counts_as_the_strictest_never_as_no_limit() {
    let (store, mut w, keys) = opened();
    let garbage = Draft {
        key: value_row_key(&CAP, &project("a")),
        kind: KIND_VALUE,
        place: store_place(&project("a")),
        body: vec![0xff, 0xff, 0xff],
        readers: None,
    };
    apply(&mut w, Batch::new().put(garbage), "a bad row");
    let v = read(&store, &keys, &CAP, &at(&[(0, "p"), (1, "a")]));
    assert_eq!((v.value, v.source), (Value::Int(0), Source::Unreadable(Some(project("a")))));
    // A row of the wrong type reads the same way.
    let wrong = ValueRow { key: SWITCH, place: project("a"), value: RowValue::Set(Value::Int(1)), standing: SlotStanding::Settled };
    let draft = Draft::of(value_row_key(&SWITCH, &project("a")), KIND_VALUE, store_place(&project("a")), &wrong);
    apply(&mut w, Batch::new().put(draft), "a wrong row");
    assert_eq!(read(&store, &keys, &SWITCH, &at(&[(0, "a")])).value, Value::Bool(false));
    // On a key with no order the unreadable row that decides reads as the declared strictest.
    let bad = Draft { key: value_row_key(&MODEL, &project("a")), kind: KIND_VALUE, place: store_place(&project("a")), body: vec![9], readers: None };
    apply(&mut w, Batch::new().put(bad), "a bad model row");
    assert_eq!(read(&store, &keys, &MODEL, &at(&[(0, "a")])).value, text("none"));
}

#[test]
fn sg_2_a_lost_default_reads_as_the_strictest() {
    let (store, mut w, keys) = opened();
    apply(&mut w, Batch::new().delete(default_row_key(&CAP)), "loss");
    let v = read(&store, &keys, &CAP, &ReadAt::vault());
    assert_eq!((v.value, v.source), (Value::Int(0), Source::DefaultLost));
    // A value row at the vault still decides: the default only stands in for a missing one.
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(6));
    assert_eq!(read(&store, &keys, &CAP, &ReadAt::vault()).value, Value::Int(6));
}

#[test]
fn sg_3_an_act_is_judged_on_the_settings_as_read_at_one_moment() {
    let (store, mut w, keys) = opened();
    let moment = store.snapshot();
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(3));
    // The tightening binds the next act; the act judged on the earlier moment keeps what it read.
    assert_eq!(value_in_force(&moment, &keys, &CAP, &ReadAt::vault()).unwrap().value, Value::Int(10));
    assert_eq!(read(&store, &keys, &CAP, &ReadAt::vault()).value, Value::Int(3));
    // A loosening after a moment does not reach back to it.
    let tight = store.snapshot();
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(30));
    assert_eq!(value_in_force(&tight, &keys, &CAP, &ReadAt::vault()).unwrap().value, Value::Int(3));
    // A change judged on a moment is refused when its row moved before it lands.
    let stale = set(&tight, &keys, &CAP, SettingPlace::Vault, Value::Int(2)).unwrap();
    let err = w.apply(Change::from_batch(stale, &stamp("late"))).unwrap_err();
    assert_eq!(err.word, core_rows::store::words::STALE);
}

#[test]
fn the_strictest_wins_along_every_parent_of_a_project_with_two_parents() {
    let (store, mut w, keys) = opened();
    for (place, cap, wait) in [(SettingPlace::Vault, 10, 60), (project("a"), 7, 100), (project("b"), 5, 30), (project("r"), 8, 45)] {
        set_now(&store, &mut w, &keys, &CAP, place, Value::Int(cap));
        set_now(&store, &mut w, &keys, &WAIT, place, Value::Int(wait));
    }
    let p = at(&[(0, "p"), (1, "a"), (1, "b"), (2, "r")]);
    let cap = read(&store, &keys, &CAP, &p);
    assert_eq!((cap.value, cap.source), (Value::Int(5), Source::Row(project("b"))));
    assert_eq!(read(&store, &keys, &WAIT, &p).value, Value::Int(100));
    // The order the Gate lists the two parents in changes nothing.
    let swapped = at(&[(2, "r"), (1, "b"), (1, "a"), (0, "p")]);
    assert_eq!(read(&store, &keys, &CAP, &swapped).value, Value::Int(5));
}

#[test]
fn a_person_and_a_machine_row_narrow_too() {
    let (store, mut w, keys) = opened();
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Person(id("agent")), Value::Int(4));
    set_now(&store, &mut w, &keys, &RESIDENCE, SettingPlace::Machine(id("m")), text("partial"));
    let reader = ReadAt { chain: chain(&[(0, "p")]), person: Some(id("agent")), machine: Some(id("m")), item: None, row: None };
    let cap = read(&store, &keys, &CAP, &reader);
    assert_eq!((cap.value, cap.source), (Value::Int(4), Source::Row(SettingPlace::Person(id("agent")))));
    assert_eq!(read(&store, &keys, &RESIDENCE, &reader).value, text("partial"));
    assert_eq!(read(&store, &keys, &RESIDENCE, &ReadAt::vault()).value, text("full"), "another machine reads the default");
}

/// Cards T28 and T30: a family of keys holds one value per item (a line); an item's row meets the vault's as a
/// machine's does, a key with no order reads the item's own row, another item reads the vault's, and the slot of an
/// item's row reads back from a feed entry's key.
#[test]
fn a_family_key_holds_one_value_per_item_and_each_items_row_meets_the_vaults() {
    use PlaceKind::*;
    const PER_LINE: Name = Name::new("test.line.cap_per_day");
    const LINE_MODEL: Name = Name::new("test.line.model");
    let mut all = decls();
    all.push((CORE, KeyDecl::new(PER_LINE, Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter).at(&[Vault, Item])));
    all.push((CORE, KeyDecl::new(LINE_MODEL, text("local"), text("none"), CompareRule::NotComparable).at(&[Vault, Item])));
    let keys = KeyTable::build(all).unwrap();
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    let (a, b) = (id("line a"), id("line b"));
    let after = store.snapshot().seq();
    set_now(&store, &mut w, &keys, &PER_LINE, SettingPlace::Item(a), Value::Int(4));
    let entry = store.feed_since(after).pop().unwrap();
    assert_eq!(slot_of_row_key(&entry.key), Some(SlotId { key: PER_LINE, place: SettingPlace::Item(a) }));
    assert_eq!(SettingPlace::Item(a).location(id("world")), core_rows::scope::Location::Vault);
    let in_a = read(&store, &keys, &PER_LINE, &ReadAt::item(a));
    assert_eq!((in_a.value, in_a.source), (Value::Int(4), Source::Row(SettingPlace::Item(a))));
    assert_eq!(read(&store, &keys, &PER_LINE, &ReadAt::item(b)).value, Value::Int(10), "another item reads the vault's");
    set_now(&store, &mut w, &keys, &PER_LINE, SettingPlace::Vault, Value::Int(2));
    assert_eq!(read(&store, &keys, &PER_LINE, &ReadAt::item(a)).value, Value::Int(2), "the vault's tighter row binds every item");
    set_now(&store, &mut w, &keys, &LINE_MODEL, SettingPlace::Item(b), text("remote"));
    assert_eq!(read(&store, &keys, &LINE_MODEL, &ReadAt::item(b)).value, text("remote"), "no order: the item's own row decides");
    assert_eq!(read(&store, &keys, &LINE_MODEL, &ReadAt::item(a)).value, text("local"));
    let not_admitted = set(&store.snapshot(), &keys, &CAP, SettingPlace::Item(a), Value::Int(1)).unwrap_err();
    assert_eq!(not_admitted.word, words::PLACE_NOT_ADMITTED, "a key that declares no item holds no value per item");
}

#[test]
fn a_key_with_no_order_reads_the_narrowest_row() {
    let (store, mut w, keys) = opened();
    set_now(&store, &mut w, &keys, &MODEL, SettingPlace::Vault, text("cloud"));
    set_now(&store, &mut w, &keys, &MODEL, project("r"), text("x"));
    set_now(&store, &mut w, &keys, &MODEL, project("a"), text("y"));
    let v = read(&store, &keys, &MODEL, &at(&[(0, "p"), (1, "a"), (2, "r")]));
    assert_eq!((v.value, v.source), (text("y"), Source::Row(project("a"))));
    assert_eq!(read(&store, &keys, &MODEL, &at(&[(0, "q")])).value, text("cloud"));
}

#[test]
fn two_parents_at_one_distance_that_disagree_on_a_key_with_no_order_read_the_strictest() {
    let (store, mut w, keys) = opened();
    set_now(&store, &mut w, &keys, &MODEL, project("a"), text("y"));
    set_now(&store, &mut w, &keys, &MODEL, project("b"), text("z"));
    let v = read(&store, &keys, &MODEL, &at(&[(0, "p"), (1, "a"), (1, "b")]));
    assert_eq!((v.value, v.source, v.standing), (text("none"), Source::Conflict, SlotStanding::Conflict));
    set_now(&store, &mut w, &keys, &MODEL, project("b"), text("y"));
    assert_eq!(read(&store, &keys, &MODEL, &at(&[(0, "p"), (1, "a"), (1, "b")])).value, text("y"));
}

#[test]
fn the_role_table_reads_entry_by_entry_and_an_unreadable_one_mints_nothing() {
    let (store, mut w, keys) = opened();
    assert_eq!(
        read(&store, &keys, &ROLES, &ReadAt::vault()).value,
        roles(&[("admin", &["read", "write"]), ("guest", &["read"])])
    );
    let bad = Draft { key: value_row_key(&ROLES, &SettingPlace::Vault), kind: KIND_VALUE, place: store_place(&SettingPlace::Vault), body: vec![7, 7], readers: None };
    apply(&mut w, Batch::new().put(bad), "a bad role table");
    assert_eq!(read(&store, &keys, &ROLES, &ReadAt::vault()).value, roles(&[]), "no role holds a power");
}

// --- the classification the Gate judges by ----------------------------------------------------

#[test]
fn a_change_is_classified_by_the_key_rule_against_the_row_it_replaces() {
    let (store, mut w, keys) = opened();
    let owner = Actor::Person(id("owner"));
    let kin = Kin::default();
    let class = |store: &Store, key: &Name, place, after: Option<&Value>| {
        classify_change(&store.snapshot(), &keys, &owner, &kin, key, place, after).unwrap().direction
    };
    // At the vault, against the default it stands in for.
    assert_eq!(class(&store, &CAP, SettingPlace::Vault, Some(&Value::Int(5))), Direction::Tightens);
    assert_eq!(class(&store, &CAP, SettingPlace::Vault, Some(&Value::Int(20))), Direction::Loosens);
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(5));
    assert_eq!(class(&store, &CAP, SettingPlace::Vault, None), Direction::Loosens, "a clear leaves the default, 10");
    // Below the vault: adding a row only narrows; clearing one drops a bound.
    assert_eq!(class(&store, &CAP, project("a"), Some(&Value::Int(50))), Direction::Tightens);
    set_now(&store, &mut w, &keys, &CAP, project("a"), Value::Int(50));
    assert_eq!(class(&store, &CAP, project("a"), None), Direction::Loosens, "even a row that does not bind");
    assert_eq!(class(&store, &CAP, project("a"), Some(&Value::Int(60))), Direction::Loosens);
    // A key with no order has no safe move.
    assert_eq!(class(&store, &MODEL, project("a"), Some(&text("y"))), Direction::CannotCompare);
    assert_eq!(class(&store, &MODEL, SettingPlace::Vault, Some(&text("local"))), Direction::Same);
    // A lost default stands as the strictest.
    apply(&mut w, Batch::new().delete(default_row_key(&WAIT)), "loss");
    assert_eq!(class(&store, &WAIT, SettingPlace::Vault, Some(&Value::Int(60))), Direction::Loosens);
    // A pack's changed default, against the accepted one.
    let pack = Actor::Pack(Name::new("mail"));
    let pack_kin = Kin { pack_keys: [CAP].into(), ..Kin::default() };
    let moved = classify_default(&store.snapshot(), &keys, &pack, &pack_kin, &CAP, &Value::Int(9)).unwrap();
    assert_eq!(moved, MoveClass { direction: Direction::Tightens, relation: RowRelation::OwnLayer });
}

#[test]
fn the_row_is_the_actors_own_its_childs_its_own_layer_or_another_ones() {
    let me = id("agent");
    let kin = Kin { children: [id("child")].into(), pack_keys: [CAP].into() };
    let value = |place| SlotRef::Value { key: CAP, place };
    assert_eq!(relation(&Actor::Person(me), &value(SettingPlace::Person(me)), &kin), RowRelation::Own);
    assert_eq!(relation(&Actor::Person(me), &value(SettingPlace::Person(id("child"))), &kin), RowRelation::Child);
    assert_eq!(relation(&Actor::Person(me), &value(SettingPlace::Person(id("stranger"))), &kin), RowRelation::Other);
    assert_eq!(relation(&Actor::Person(me), &value(project("a")), &kin), RowRelation::Other, "a project's row has no subject");
    assert_eq!(relation(&Actor::Machine(id("m")), &value(SettingPlace::Machine(id("m"))), &kin), RowRelation::Own);
    let pack = Actor::Pack(Name::new("mail"));
    assert_eq!(relation(&pack, &SlotRef::Default { key: CAP }, &kin), RowRelation::OwnLayer);
    assert_eq!(relation(&pack, &SlotRef::Default { key: WAIT }, &kin), RowRelation::Other);
    assert!(RowRelation::Child.tightens_freely() && !RowRelation::Other.tightens_freely());
}

// --- the signed slot (SG-1) -------------------------------------------------------------------

fn owner_proofs() -> ActProofs {
    ActProofs { decider: Some(Actor::Person(id("owner"))), power_live: true, doubt: Doubt::None, kin: Kin::default() }
}
fn unproved() -> ActProofs {
    ActProofs { decider: None, power_live: false, doubt: Doubt::None, kin: Kin::default() }
}

struct TestAct {
    id: Id,
    kind: Name,
    payload: Vec<u8>,
}

fn act(name: &str, writes: Vec<SlotWrite>) -> TestAct {
    let kind = if writes.len() == 1 { ACT_SET } else { ACT_BATCH };
    TestAct { id: id(name), kind, payload: SettingActPayload { writes }.encode() }
}

/// The fold of the slot's own rule with nothing handed but the proofs, for the tests of the slot's life: no Owner is
/// proved (a key's supplied check is told "under a Grant"), no ancestry (the act replaces the heads it names) and no
/// row (a write at a row is not held). No caller outside these tests folds so: the Gate folds through
/// `SettingFold`, which hands all three.
fn fold(part: &mut SettingPart, a: &TestAct, proofs: &ActProofs, keys: &KeyTable) -> Result<(), core_base::register::Refusal> {
    use crate::slot::{CountsBy, SettingAct, fold_act_per_key};
    let by_proofs = |_: &Name, place: &SettingPlace| if place.row().is_some() { CountsBy::NotHeld } else { CountsBy::Proofs };
    fold_act_per_key(part, &SettingAct { id: a.id, kind: &a.kind, payload: &a.payload, line: None, asks: None }, keys, &by_proofs, proofs, ChangeSigner::UnderGrant, &BTreeSet::new(), false)
}

fn vault_slot(key: &Name) -> SlotId {
    SlotId { key: key.clone(), place: SettingPlace::Vault }
}

const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];

#[test]
fn sg_1_two_machines_read_the_same_value_whatever_order_the_acts_arrived() {
    let keys = table();
    let acts = [
        act("a0", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(10), vec![])]),
        act("a1", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(20), vec![id("a0")])]),
        act("a2", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(5), vec![id("a0")])]),
    ];
    let mut parts = Vec::new();
    for order in ORDERS {
        let mut part = SettingPart::new();
        for i in order {
            fold(&mut part, &acts[i], &owner_proofs(), &keys).unwrap();
        }
        let (value, standing) = part.read(&vault_slot(&CAP), &keys, &SlotRead::Value(Value::Int(10))).unwrap();
        assert_eq!((value, standing), (SlotRead::Value(Value::Int(5)), SlotStanding::Settled), "two acts that did not see each other meet at the stricter");
        parts.push(part);
    }
    assert!(parts.windows(2).all(|p| p[0] == p[1]), "the same part whatever the order");
}

#[test]
fn sg_1_on_a_key_with_no_order_concurrent_acts_conflict_and_the_last_agreed_value_stays() {
    let keys = table();
    let acts = [
        act("m0", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("x"), vec![])]),
        act("m1", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("y"), vec![id("m0")])]),
        act("m2", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("z"), vec![id("m0")])]),
    ];
    for order in ORDERS {
        let mut part = SettingPart::new();
        for i in order {
            fold(&mut part, &acts[i], &owner_proofs(), &keys).unwrap();
        }
        let read = part.read(&vault_slot(&MODEL), &keys, &SlotRead::Value(text("local"))).unwrap();
        assert_eq!(read, (SlotRead::Value(text("x")), SlotStanding::Conflict));
        // An act that saw them all replaces them.
        let m3 = act("m3", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("w"), vec![id("m1"), id("m2")])]);
        fold(&mut part, &m3, &owner_proofs(), &keys).unwrap();
        assert_eq!(part.read(&vault_slot(&MODEL), &keys, &SlotRead::NoRow).unwrap(), (SlotRead::Value(text("w")), SlotStanding::Settled));
    }
}

#[test]
fn a_replayed_act_changes_nothing() {
    let keys = table();
    let a = act("once", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(3), vec![])]);
    let mut part = SettingPart::new();
    fold(&mut part, &a, &owner_proofs(), &keys).unwrap();
    let before = part.clone();
    fold(&mut part, &a, &owner_proofs(), &keys).unwrap();
    assert_eq!(part, before);
}

#[test]
fn a_proposal_changes_nothing_until_its_proof_arrives() {
    let keys = table();
    let mut part = SettingPart::new();
    fold(&mut part, &act("p0", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(10), vec![])]), &owner_proofs(), &keys).unwrap();
    let loosen = act("p1", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(40), vec![id("p0")])]);
    fold(&mut part, &loosen, &unproved(), &keys).unwrap();
    let empty = SlotRead::Value(Value::Int(10));
    assert_eq!(part.read(&vault_slot(&CAP), &keys, &empty).unwrap(), (SlotRead::Value(Value::Int(10)), SlotStanding::Pending));
    recount(&mut part, &id("p1"), &owner_proofs(), &keys).unwrap();
    assert_eq!(part.read(&vault_slot(&CAP), &keys, &empty).unwrap(), (SlotRead::Value(Value::Int(40)), SlotStanding::Settled));
    assert_eq!(recount(&mut part, &id("nobody"), &owner_proofs(), &keys).unwrap_err().word, words::ACT_NOT_HELD);
}

#[test]
fn a_held_head_reads_the_stricter_of_its_value_and_what_it_replaced() {
    let keys = table();
    let held = ActProofs { doubt: Doubt::OwnCounting, ..owner_proofs() };
    let mut part = SettingPart::new();
    fold(&mut part, &act("h0", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(10), vec![])]), &owner_proofs(), &keys).unwrap();
    fold(&mut part, &act("h1", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(20), vec![id("h0")])]), &held, &keys).unwrap();
    assert_eq!(part.read(&vault_slot(&CAP), &keys, &SlotRead::NoRow).unwrap(), (SlotRead::Value(Value::Int(10)), SlotStanding::Held));
    fold(&mut part, &act("h2", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(4), vec![id("h1")])]), &held, &keys).unwrap();
    assert_eq!(part.read(&vault_slot(&CAP), &keys, &SlotRead::NoRow).unwrap().0, SlotRead::Value(Value::Int(4)));
    // This machine's counting lets the chain through.
    recount(&mut part, &id("h1"), &owner_proofs(), &keys).unwrap();
    recount(&mut part, &id("h2"), &owner_proofs(), &keys).unwrap();
    assert_eq!(part.read(&vault_slot(&CAP), &keys, &SlotRead::NoRow).unwrap(), (SlotRead::Value(Value::Int(4)), SlotStanding::Settled));
}

#[test]
fn an_agent_on_its_own_row_makes_a_safe_move_and_elsewhere_proposes() {
    let keys = table();
    let agent = ActProofs { decider: Some(Actor::Person(id("agent"))), power_live: false, doubt: Doubt::None, kin: Kin::default() };
    let own = SlotRef::Value { key: CAP, place: SettingPlace::Person(id("agent")) };
    assert_eq!(counts_for(&agent, &own), CountsFor::SafeMove);
    assert_eq!(counts_for(&agent, &SlotRef::Value { key: CAP, place: SettingPlace::Vault }), CountsFor::Proposal);
    assert_eq!(counts_for(&ActProofs { doubt: Doubt::Entry, ..owner_proofs() }, &own), CountsFor::SafeMove);
    let mut part = SettingPart::new();
    let slot = SlotId { key: CAP, place: SettingPlace::Person(id("agent")) };
    fold(&mut part, &act("g0", vec![SlotWrite::set(CAP, slot.place, &Value::Int(3), vec![])]), &agent, &keys).unwrap();
    assert_eq!(part.read(&slot, &keys, &SlotRead::NoRow).unwrap().0, SlotRead::Value(Value::Int(3)), "adding a row only narrows");
    // Its loosening of its own row is held to what it replaced.
    fold(&mut part, &act("g1", vec![SlotWrite::set(CAP, slot.place, &Value::Int(30), vec![id("g0")])]), &agent, &keys).unwrap();
    assert_eq!(part.read(&slot, &keys, &SlotRead::NoRow).unwrap().0, SlotRead::Value(Value::Int(3)));
    // A safe move at the vault (an owner act whose carrier raced its removal) lands only as far
    // as it narrows the accepted default.
    let in_doubt = ActProofs { doubt: Doubt::Entry, ..owner_proofs() };
    let accepted = SlotRead::Value(Value::Int(10));
    let mut vault = SettingPart::new();
    fold(&mut vault, &act("v0", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(50), vec![])]), &in_doubt, &keys).unwrap();
    assert_eq!(vault.read(&vault_slot(&CAP), &keys, &accepted).unwrap().0, SlotRead::Value(Value::Int(10)));
    fold(&mut vault, &act("v1", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(4), vec![id("v0")])]), &in_doubt, &keys).unwrap();
    assert_eq!(vault.read(&vault_slot(&CAP), &keys, &accepted).unwrap().0, SlotRead::Value(Value::Int(4)));
    // A child's row is its parent's to tighten.
    let parent = ActProofs { decider: Some(Actor::Person(id("lead"))), kin: Kin { children: [id("agent")].into(), ..Kin::default() }, ..agent };
    assert_eq!(counts_for(&parent, &own), CountsFor::SafeMove);
}

#[test]
fn an_unreadable_value_reads_the_strictest_and_a_holders_act_that_saw_it_replaces_it() {
    let (store, mut w, keys) = opened();
    let mut part = SettingPart::new();
    let bad = TestAct {
        id: id("bad"),
        kind: ACT_SET,
        payload: SettingActPayload { writes: vec![SlotWrite { key: SWITCH, place: SettingPlace::Vault, value: Written::Set(vec![0xff]), seen: vec![] }] }.encode(),
    };
    fold(&mut part, &bad, &owner_proofs(), &keys).unwrap();
    assert_eq!(part.read(&vault_slot(&SWITCH), &keys, &SlotRead::NoRow).unwrap().1, SlotStanding::Unreadable);
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "projection");
    let v = read(&store, &keys, &SWITCH, &ReadAt::vault());
    assert_eq!((v.value, v.standing), (Value::Bool(false), SlotStanding::Unreadable));
    fold(&mut part, &act("fix", vec![SlotWrite::set(SWITCH, SettingPlace::Vault, &Value::Bool(true), vec![id("bad")])]), &owner_proofs(), &keys).unwrap();
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "projection");
    let v = read(&store, &keys, &SWITCH, &ReadAt::vault());
    assert_eq!((v.value, v.standing), (Value::Bool(true), SlotStanding::Settled));
}

#[test]
fn a_signed_act_on_a_key_of_one_machine_or_of_another_kind_is_refused_and_changes_nothing() {
    let keys = table();
    let mut part = SettingPart::new();
    let install = act("i", vec![SlotWrite::set(RESIDENCE, SettingPlace::Machine(id("m")), &text("partial"), vec![])]);
    assert_eq!(fold(&mut part, &install, &owner_proofs(), &keys).unwrap_err().word, words::INSTALL_KEY_DOES_NOT_TRAVEL);
    let other = TestAct { id: id("o"), kind: Name::new("grant.mint"), payload: vec![] };
    assert_eq!(fold(&mut part, &other, &owner_proofs(), &keys).unwrap_err().word, words::NOT_A_SETTING_ACT);
    let garbage = TestAct { id: id("g"), kind: ACT_BATCH, payload: vec![1, 2, 3] };
    assert_eq!(fold(&mut part, &garbage, &owner_proofs(), &keys).unwrap_err().word, words::ACT_UNREADABLE);
    let twice = TestAct {
        id: id("t"),
        kind: ACT_BATCH,
        payload: SettingActPayload {
            writes: vec![
                SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(1), vec![]),
                SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(2), vec![]),
            ],
        }
        .encode(),
    };
    assert_eq!(fold(&mut part, &twice, &owner_proofs(), &keys).unwrap_err().word, words::ACT_UNREADABLE);
    let set_of_two = TestAct { kind: ACT_SET, ..act("s2", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(1), vec![]), SlotWrite::set(WAIT, SettingPlace::Vault, &Value::Int(1), vec![])]) };
    assert_eq!(fold(&mut part, &set_of_two, &owner_proofs(), &keys).unwrap_err().word, words::ACT_UNREADABLE);
    assert_eq!(part, SettingPart::new());
}

#[test]
fn a_key_this_build_does_not_know_folds_inert_and_counts_when_the_build_learns_it() {
    let later = Name::new("test.later");
    let old = table();
    let mut part = SettingPart::new();
    fold(&mut part, &act("l0", vec![SlotWrite::set(later.clone(), SettingPlace::Vault, &Value::Int(2), vec![])]), &owner_proofs(), &old).unwrap();
    assert!(part.read(&vault_slot(&later), &old, &SlotRead::NoRow).is_none());
    let mut with = decls();
    with.push((CORE, KeyDecl::new(later.clone(), Value::Int(4), Value::Int(0), CompareRule::SmallerIsStricter)));
    let new = KeyTable::build(with).unwrap();
    assert_eq!(part.read(&vault_slot(&later), &new, &SlotRead::Value(Value::Int(4))).unwrap().0, SlotRead::Value(Value::Int(2)));
}

#[test]
fn with_no_root_the_rows_are_the_state_and_the_rooting_signs_one_batch_for_them() {
    let (store, mut w, keys) = opened();
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(7));
    set_now(&store, &mut w, &keys, &CAP, project("a"), Value::Int(3));
    set_now(&store, &mut w, &keys, &RESIDENCE, SettingPlace::Machine(id("m")), text("partial"));
    let bad = Draft { key: value_row_key(&SWITCH, &SettingPlace::Person(id("p"))), kind: KIND_VALUE, place: store_place(&SettingPlace::Vault), body: vec![0xee], readers: None };
    apply(&mut w, Batch::new().put(bad), "a bad row");
    let view = store.snapshot();
    // With no root the Gate makes Setting's part from the rows of this one machine.
    let rows = SettingPart::from_rows(&view);
    assert_eq!(rows.read(&SlotId { key: CAP, place: project("a") }, &keys, &SlotRead::NoRow).unwrap(), (SlotRead::Value(Value::Int(3)), SlotStanding::Settled));
    assert_eq!(projection(&view, &rows, &keys).wants.len(), 1, "only the unreadable row is not yet in the form the fold gives");
    // The rooting install signs one batch act for the rows it holds; a machine's own rows stay.
    let payload = rooting_payload(&view, &keys);
    assert_eq!(payload.writes.len(), 3);
    assert!(payload.writes.iter().all(|w| w.key != RESIDENCE));
    let unreadable = payload.writes.iter().find(|w| w.key == SWITCH).unwrap();
    assert_eq!(unreadable.value, Written::Set(encode_value(&Value::Bool(false))), "signed as the strictest, the value it read as");
    let rooting = TestAct { id: id("rooting"), kind: ACT_BATCH, payload: payload.encode() };
    let mut part = SettingPart::new();
    fold(&mut part, &rooting, &owner_proofs(), &keys).unwrap();
    let batch = projection(&view, &part, &keys);
    assert_eq!(batch.wants.len(), 1, "every other row already is what the fold gives");
    apply(&mut w, batch, "projection");
    let reader = ReadAt { chain: chain(&[(0, "a")]), person: Some(id("p")), ..ReadAt::vault() };
    assert_eq!(read(&store, &keys, &SWITCH, &reader).value, Value::Bool(false), "the rooting loosened nothing");
    assert_eq!(read(&store, &keys, &CAP, &reader).value, Value::Int(3));
}

#[test]
fn the_projection_writes_the_rows_from_the_fold() {
    let (store, mut w, keys) = opened();
    let mut part = SettingPart::new();
    fold(&mut part, &act("c0", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(4), vec![]), SlotWrite::set(CAP, project("a"), &Value::Int(2), vec![])]), &owner_proofs(), &keys).unwrap();
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "projection");
    assert_eq!(read(&store, &keys, &CAP, &ReadAt::vault()).value, Value::Int(4));
    assert_eq!(read(&store, &keys, &CAP, &at(&[(0, "a")])).value, Value::Int(2));
    assert!(projection(&store.snapshot(), &part, &keys).is_empty(), "the same basis writes nothing");
    // A clear at the vault leaves no row: the read follows the accepted default.
    fold(&mut part, &act("c1", vec![SlotWrite::clear(CAP, SettingPlace::Vault, vec![id("c0")])]), &owner_proofs(), &keys).unwrap();
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "projection");
    let v = read(&store, &keys, &CAP, &ReadAt::vault());
    assert_eq!((v.value, v.source), (Value::Int(10), Source::Default));
}

#[test]
fn sg_2_a_proposal_on_the_vaults_empty_slot_writes_no_row_so_a_tighter_default_still_reaches_it() {
    let (store, mut w, keys) = opened();
    let mut part = SettingPart::new();
    fold(&mut part, &act("q0", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(99), vec![])]), &unproved(), &keys).unwrap();
    assert_eq!(part.read(&vault_slot(&CAP), &keys, &SlotRead::Value(Value::Int(10))).unwrap().1, SlotStanding::Pending);
    assert!(projection(&store.snapshot(), &part, &keys).is_empty(), "the proposal gives nothing of its own");
    apply(&mut w, accept_default(&store.snapshot(), &keys, &CAP, Value::Int(6)).unwrap(), "a tighter default");
    assert_eq!(read(&store, &keys, &CAP, &ReadAt::vault()).value, Value::Int(6));
}

// --- the hook (SG-4) ---------------------------------------------------------------------------

#[test]
fn sg_4_no_code_of_a_pack_runs_inside_the_write_the_hook_is_data() {
    let (store, _w, keys) = opened();
    let decl = keys.get(&CAP).unwrap();
    assert_eq!(decl.on_change, ChangeHook { jobs_armed_again: vec![JOB], waits_cleared: vec![WAITS] });
    let bytes = postcard::to_allocvec(&decl.on_change).unwrap();
    assert_eq!(postcard::from_bytes::<ChangeHook>(&bytes).unwrap(), decl.on_change, "names only: it travels as data");
    // The set writes the row and nothing else: the Gate applies the hook in the same commit.
    let batch = set(&store.snapshot(), &keys, &CAP, SettingPlace::Vault, Value::Int(3)).unwrap();
    assert!(batch.wants.iter().all(|w| matches!(w, Want::Put(d) if d.key.table == TABLE_VALUE)));
    assert!(KeyTable::empty().is_empty());
}

// --- the ONE mark of a key: risky or normal --------------------------------------------------------

const GUARD: Name = Name::new("test.guard_before_a_loss");
const CONFIRMED: Name = Name::new("voice.clone.confirmed");

/// The test keys, one guard declared risky, and a confirmation key spelled as a pack would declare it.
fn marked() -> (Store, WriteHandle, KeyTable) {
    let mut all = decls();
    all.push((CORE, KeyDecl::new(GUARD, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).risky()));
    all.push((Name::new("voice"), confirmation_key()));
    let keys = KeyTable::build(all).expect("the marked keys hold together");
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    (store, w, keys)
}

/// A confirmation key with the fields of a declaration: Bool, false is stricter, default and strictest false, at the
/// vault, `sync: vault`, `restore: live`, risky from the start.
fn confirmation_key() -> KeyDecl {
    KeyDecl::new(CONFIRMED, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter)
        .at(&[PlaceKind::Vault])
        .sync(Sync::Vault)
        .restore(Restore::Live)
        .risky()
}

fn owner() -> Caller<'static> {
    Caller { is_owner: true, owner_grants: &[] }
}

/// Cloud-link line 6: a confirmation key is sayable with a declaration's fields. Each read source starts confirmed
/// (the vault's row, then the accepted default), and each is then lost and made unreadable apart: every case reads not
/// confirmed, and the source says which it was (SG-2).
#[test]
fn a_confirmation_key_is_sayable_and_a_lost_or_unreadable_row_reads_not_confirmed() {
    let (store, mut w, keys) = marked();
    assert_eq!(keys.require(&CONFIRMED).unwrap().set_by, SetBy::Risky);
    let now = |store: &Store| {
        let r = read(store, &keys, &CONFIRMED, &ReadAt::vault());
        (r.value, r.source)
    };
    let garbage = |key, kind| Draft { key, kind, place: store_place(&SettingPlace::Vault), body: vec![0xff], readers: None };
    let vault_row = value_row_key(&CONFIRMED, &SettingPlace::Vault);
    let no = Value::Bool(false);
    // The vault's row: confirmed; missing, it reads the accepted default; unreadable, the strictest.
    set_now(&store, &mut w, &keys, &CONFIRMED, SettingPlace::Vault, Value::Bool(true));
    assert_eq!(now(&store), (Value::Bool(true), Source::Row(SettingPlace::Vault)));
    apply(&mut w, Batch::new().delete(vault_row.clone()), "the vault's row is lost");
    assert_eq!(now(&store), (no.clone(), Source::Default));
    set_now(&store, &mut w, &keys, &CONFIRMED, SettingPlace::Vault, Value::Bool(true));
    apply(&mut w, Batch::new().put(garbage(vault_row.clone(), KIND_VALUE)), "the vault's row is unreadable");
    assert_eq!(now(&store), (no.clone(), Source::Unreadable(Some(SettingPlace::Vault))));
    // The accepted default: confirmed; unreadable, the strictest; missing, the strictest as a lost default.
    apply(&mut w, Batch::new().delete(vault_row), "no row at the vault");
    apply(&mut w, accept_default(&store.snapshot(), &keys, &CONFIRMED, Value::Bool(true)).unwrap(), "a default of yes");
    assert_eq!(now(&store), (Value::Bool(true), Source::Default));
    apply(&mut w, Batch::new().put(garbage(default_row_key(&CONFIRMED), KIND_DEFAULT)), "the default is unreadable");
    assert_eq!(now(&store), (no.clone(), Source::Unreadable(None)));
    apply(&mut w, Batch::new().delete(default_row_key(&CONFIRMED)), "the default is lost");
    assert_eq!(now(&store), (no, Source::DefaultLost));
}

#[test]
fn a_risky_key_is_changed_by_the_owner_or_under_a_standing_grant_of_the_owners_that_names_it() {
    let (store, _w, keys) = marked();
    let mark = mark_in_force(&store.snapshot(), &keys, &GUARD).unwrap();
    assert_eq!(mark, SetBy::Risky);
    assert_eq!(may_change(&GUARD, mark, &owner()), Ok(MayChange::Owner));
    let names_it = [OwnerGrant { grant: id("grant for the guard"), keys: vec![GUARD] }];
    let agent = Caller { is_owner: false, owner_grants: &names_it };
    assert_eq!(may_change(&GUARD, mark, &agent), Ok(MayChange::UnderOwnerGrant(id("grant for the guard"))));
    // A Grant of the Owner's that names another key, or none (a Grant taken back is not handed in): refused, naming the key.
    let other = [OwnerGrant { grant: id("grant for the cap"), keys: vec![CAP] }];
    for grants in [&other[..], &[][..]] {
        let refused = may_change(&GUARD, mark, &Caller { is_owner: false, owner_grants: grants }).unwrap_err();
        assert_eq!(refused.word, words::RISKY_NEEDS_OWNER);
        assert!(refused.why.contains(GUARD.as_str()), "the refusal names the Setting that would let it through");
    }
    // Two Grants that name it: the first by id, in either order they are handed in (old FIX 8268).
    let (g1, g2) = (OwnerGrant { grant: id("g1"), keys: vec![GUARD] }, OwnerGrant { grant: id("g2"), keys: vec![CAP, GUARD] });
    let first = id("g1").min(id("g2"));
    for both in [[g1.clone(), g2.clone()], [g2, g1]] {
        assert_eq!(may_change(&GUARD, mark, &Caller { is_owner: false, owner_grants: &both }), Ok(MayChange::UnderOwnerGrant(first)));
    }
    // A normal key: the ordinary check of the Gate decides.
    let normal = mark_in_force(&store.snapshot(), &keys, &CAP).unwrap();
    assert_eq!(may_change(&CAP, normal, &Caller { is_owner: false, owner_grants: &[] }), Ok(MayChange::Ordinary));
}

#[test]
fn the_owner_alone_moves_the_mark_both_ways_and_each_move_is_one_row_in_the_list_of_changes() {
    let (store, mut w, keys) = marked();
    let names_it = [OwnerGrant { grant: id("grant for the guard"), keys: vec![GUARD] }];
    let refused = move_mark(&store.snapshot(), &keys, &GUARD, SetBy::Normal, &Caller { is_owner: false, owner_grants: &names_it }).unwrap_err();
    assert_eq!(refused.word, words::MARK_NEEDS_OWNER);
    // Risky to normal: one row of `setting.mark`; whoever holds the ordinary Grant now changes the key.
    apply(&mut w, move_mark(&store.snapshot(), &keys, &GUARD, SetBy::Normal, &owner()).unwrap(), "the owner relaxes the mark");
    assert!(store.snapshot().get(&mark_row_key(&GUARD)).is_some());
    let mark = mark_in_force(&store.snapshot(), &keys, &GUARD).unwrap();
    assert_eq!(may_change(&GUARD, mark, &Caller { is_owner: false, owner_grants: &[] }), Ok(MayChange::Ordinary));
    // The same move again writes nothing (SG17); and back to risky.
    assert!(move_mark(&store.snapshot(), &keys, &GUARD, SetBy::Normal, &owner()).unwrap().is_empty());
    apply(&mut w, move_mark(&store.snapshot(), &keys, &GUARD, SetBy::Risky, &owner()).unwrap(), "the owner makes it risky again");
    assert_eq!(mark_in_force(&store.snapshot(), &keys, &GUARD).unwrap(), SetBy::Risky);
    // A normal key made risky by the Owner; a mark row that cannot be read reads risky.
    apply(&mut w, move_mark(&store.snapshot(), &keys, &CAP, SetBy::Risky, &owner()).unwrap(), "the owner makes the cap risky");
    assert_eq!(mark_in_force(&store.snapshot(), &keys, &CAP).unwrap(), SetBy::Risky);
    let bad = Draft { key: mark_row_key(&WAIT), kind: KIND_MARK, place: store_place(&SettingPlace::Vault), body: vec![7], readers: None };
    apply(&mut w, Batch::new().put(bad), "a bad mark row");
    assert_eq!(mark_in_force(&store.snapshot(), &keys, &WAIT).unwrap(), SetBy::Risky);
}

/// The read the taint line takes (FLAGS-DECIDED 26), and the pure classification under it.
#[test]
fn relaxed_risky_lists_the_risky_keys_now_relaxed_and_no_normal_change() {
    let (store, mut w, keys) = marked();
    assert!(relaxed_risky(&store.snapshot(), &keys).is_empty());
    // A normal key loosened is a row in the list of changes, not taint.
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(1_000));
    assert!(relaxed_risky(&store.snapshot(), &keys).is_empty());
    // The Owner switches the guard off: the risky key stands relaxed by its value.
    set_now(&store, &mut w, &keys, &GUARD, SettingPlace::Vault, Value::Bool(false));
    let relaxed = relaxed_risky(&store.snapshot(), &keys);
    assert_eq!(relaxed.len(), 1);
    assert_eq!((relaxed[0].key.clone(), relaxed[0].value_looser, relaxed[0].mark_now_normal), (GUARD, true, false));
    // The Owner moves the confirmation key's mark to normal: relaxed by its mark, its value still the default.
    apply(&mut w, move_mark(&store.snapshot(), &keys, &CONFIRMED, SetBy::Normal, &owner()).unwrap(), "relax the mark");
    let relaxed = relaxed_risky(&store.snapshot(), &keys);
    let confirmed = relaxed.iter().find(|r| r.key == CONFIRMED).expect("the moved mark shows");
    assert_eq!((confirmed.mark_now_normal, confirmed.value_looser), (true, false));
    // The guard on again: it leaves the line.
    set_now(&store, &mut w, &keys, &GUARD, SettingPlace::Vault, Value::Bool(true));
    assert!(relaxed_risky(&store.snapshot(), &keys).iter().all(|r| r.key != GUARD));
    // The classification alone, from values: a normal key never stands relaxed, whatever its value.
    let cap = keys.require(&CAP).unwrap();
    assert_eq!(relaxation(cap, None, SetBy::Normal, &Value::Int(1_000)), None);
    let guard = keys.require(&GUARD).unwrap();
    assert_eq!(relaxation(guard, None, SetBy::Risky, &Value::Bool(true)), None);
    assert!(relaxation(guard, None, SetBy::Risky, &Value::Bool(false)).is_some_and(|r| r.value_looser && !r.mark_now_normal));
}

fn parts(name: &str, kind: Name, payload: Vec<u8>) -> core_rows::act::ActParts {
    core_rows::act::ActParts {
        id: id(name),
        vault: None,
        kind,
        signer: id("key of the owner"),
        seq: 1,
        parents: Vec::new(),
        at: Moment(1),
        payload,
    }
}

/// In a rooted vault the Owner's move of a mark is a signed act, folded by Setting's one fold rule: only an Owner's
/// move counts; a replay changes nothing; two Owners' moves that did not see each other read risky in either order
/// (SG-1); the mark's row is the fold's view, and with no root the rows are the state the rooting signs.
#[test]
fn the_owners_move_of_a_mark_in_a_rooted_vault_is_a_signed_act_folded_by_the_one_fold_rule() {
    use core_rows::act::FoldRule;
    let (store, mut w, keys) = marked();
    let rule = SettingFold;
    assert_eq!(rule.kinds(), ACT_KINDS);
    let proofs = owner_proofs();
    let none_before = BTreeSet::new();
    let owner = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &std::collections::BTreeMap::new(), rootings_batch: false };
    let other = SettingHanded { signer_is_owner: false, ..owner };
    let relax = parts("relax", ACT_MOVE_MARK, MarkMove { key: GUARD, to: SetBy::Normal }.encode());
    let mut part = SettingPart::new();
    assert_eq!(rule.fold_act(&mut part, &relax, &other).unwrap_err().word, words::MARK_NEEDS_OWNER);
    assert_eq!(part, SettingPart::new(), "a refused move leaves the part as it was");
    rule.fold_act(&mut part, &relax, &owner).unwrap();
    let once = part.clone();
    rule.fold_act(&mut part, &relax, &owner).unwrap();
    assert_eq!(part, once, "a replay changes nothing");
    assert_eq!(part.mark(&GUARD), Some(SetBy::Normal));
    // The fold's view: one row of `setting.mark`, and the mark in force follows it.
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "projection");
    assert_eq!(mark_in_force(&store.snapshot(), &keys, &GUARD).unwrap(), SetBy::Normal);
    assert!(projection(&store.snapshot(), &part, &keys).is_empty(), "the row already is what the fold gives");
    // Two Owners' moves that did not see each other: risky, whatever the order of arrival.
    // The moves a move saw are its ancestors as the Gate proves them, never a list in its payload.
    let back = parts("back", ACT_MOVE_MARK, MarkMove { key: CONFIRMED, to: SetBy::Normal }.encode());
    let apart = parts("apart", ACT_MOVE_MARK, MarkMove { key: CONFIRMED, to: SetBy::Risky }.encode());
    let after = parts("after", ACT_MOVE_MARK, MarkMove { key: CONFIRMED, to: SetBy::Normal }.encode());
    let both_before = BTreeSet::from([id("back"), id("apart")]);
    let after_both = SettingHanded { ancestors: &both_before, ..owner };
    for order in [[&back, &apart], [&apart, &back]] {
        let mut p = SettingPart::new();
        order.iter().for_each(|a| rule.fold_act(&mut p, a, &owner).unwrap());
        assert_eq!(p.mark(&CONFIRMED), Some(SetBy::Risky));
        rule.fold_act(&mut p, &after, &after_both).unwrap();
        assert_eq!(p.mark(&CONFIRMED), Some(SetBy::Normal), "a move that saw both decides");
    }
    // A write of a value goes through the same one call.
    let write = act("a write", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(3), vec![])]);
    rule.fold_act(&mut part, &parts("a write", write.kind, write.payload), &owner).unwrap();
    assert_eq!(part.heads(&vault_slot(&CAP)), vec![id("a write")]);
    // A key's power, key by key: the guard is risky again in a fresh part; a holder of the ordinary power who is not
    // the Owner writes a proposal, under the Owner's Grant that names it a full write; a normal key counts by the proofs.
    let names_guard = [OwnerGrant { grant: id("grant for the guard"), keys: vec![GUARD] }];
    let holder = SettingHanded { signer_is_owner: false, ..owner };
    let under_grant = SettingHanded { signer_is_owner: false, owner_grants: &names_guard, ..owner };
    let guard_off = |name: &str| act(name, vec![SlotWrite::set(GUARD, SettingPlace::Vault, &Value::Bool(false), vec![])]);
    let mut fresh = SettingPart::new();
    let off = guard_off("off by a holder");
    rule.fold_act(&mut fresh, &parts("off by a holder", off.kind, off.payload), &holder).unwrap();
    let empty = SlotRead::Value(Value::Bool(true));
    assert_eq!(fresh.read(&vault_slot(&GUARD), &keys, &empty).map(|r| r.1), Some(SlotStanding::Pending), "a proposal");
    let mut fresh = SettingPart::new();
    let off = guard_off("off under the grant");
    rule.fold_act(&mut fresh, &parts("off under the grant", off.kind, off.payload), &under_grant).unwrap();
    assert_eq!(fresh.read(&vault_slot(&GUARD), &keys, &empty), Some((SlotRead::Value(Value::Bool(false)), SlotStanding::Settled)));
    let cap = act("cap by a holder", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(2), vec![])]);
    rule.fold_act(&mut fresh, &parts("cap by a holder", cap.kind, cap.payload), &holder).unwrap();
    assert_eq!(fresh.read(&vault_slot(&CAP), &keys, &SlotRead::NoRow).map(|r| r.1), Some(SlotStanding::Settled), "normal: the proofs decide");
    // With no root the rows are the state: the moved mark reads back from its row, and the rooting signs one move for it.
    let (store, mut w, keys) = marked();
    apply(&mut w, move_mark(&store.snapshot(), &keys, &GUARD, SetBy::Normal, &self::owner()).unwrap(), "relax");
    assert_eq!(SettingPart::from_rows(&store.snapshot()).mark(&GUARD), Some(SetBy::Normal));
    assert_eq!(rooting_mark_moves(&store.snapshot(), &keys), vec![MarkMove { key: GUARD, to: SetBy::Normal }]);
}

/// A pack's proposed default is kept and changes nothing until accepted; the Owner accepts it, or a pack-trust Grant
/// with the power for the key's class; accepting writes the default alone, never the vault's own row; a proposal made
/// against a default that moved since is refused (SG7, SG16).
#[test]
fn a_packs_proposed_default_waits_for_the_owner_or_a_pack_trust_grant_for_its_class_and_sets_no_vault_value() {
    let (store, mut w, keys) = marked();
    let mail = Name::new("mail");
    apply(&mut w, propose_default(&store.snapshot(), &keys, &mail, &CAP, Value::Int(20)).unwrap(), "proposed");
    assert_eq!(read(&store, &keys, &CAP, &ReadAt::vault()).value, Value::Int(10), "a proposal changes nothing");
    let wrong = [POWER_ACCEPT_DEFAULT_RISKY];
    let refused = accept_proposed(&store.snapshot(), &keys, &mail, &CAP, &Acceptor::PackTrust { grant: id("trust"), powers: &wrong }).unwrap_err();
    assert_eq!(refused.word, words::DEFAULT_NEEDS_OWNER);
    let normal = [POWER_ACCEPT_DEFAULT_NORMAL];
    let trust = Acceptor::PackTrust { grant: id("trust"), powers: &normal };
    apply(&mut w, accept_proposed(&store.snapshot(), &keys, &mail, &CAP, &trust).unwrap(), "accepted under the Grant");
    assert_eq!(read(&store, &keys, &CAP, &ReadAt::vault()).value, Value::Int(20));
    assert_eq!(accept_proposed(&store.snapshot(), &keys, &mail, &CAP, &trust).unwrap_err().word, words::NO_PROPOSAL, "accepted once");
    // The vault's own row stands over any accepted default.
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(5));
    apply(&mut w, propose_default(&store.snapshot(), &keys, &mail, &CAP, Value::Int(30)).unwrap(), "proposed again");
    apply(&mut w, accept_proposed(&store.snapshot(), &keys, &mail, &CAP, &Acceptor::Owner).unwrap(), "the owner accepts");
    assert_eq!(read(&store, &keys, &CAP, &ReadAt::vault()).value, Value::Int(5), "no second way to set the vault's value");
    // A risky key needs the risky power; a default that moved since the proposal refuses it.
    apply(&mut w, propose_default(&store.snapshot(), &keys, &mail, &GUARD, Value::Bool(false)).unwrap(), "loosen the guard");
    assert_eq!(accept_proposed(&store.snapshot(), &keys, &mail, &GUARD, &trust).unwrap_err().word, words::DEFAULT_NEEDS_OWNER);
    apply(&mut w, accept_default(&store.snapshot(), &keys, &GUARD, Value::Bool(true)).unwrap(), "the default moves");
    let risky = [POWER_ACCEPT_DEFAULT_RISKY];
    let moved = accept_proposed(&store.snapshot(), &keys, &mail, &GUARD, &Acceptor::PackTrust { grant: id("trust"), powers: &risky });
    assert_eq!(moved.unwrap_err().word, words::PROPOSAL_MOVED);
    // An acceptance judged while the key was normal does not land after the Owner moved its mark to risky.
    apply(&mut w, propose_default(&store.snapshot(), &keys, &mail, &WAIT, Value::Int(30)).unwrap(), "proposed for a normal key");
    let judged = accept_proposed(&store.snapshot(), &keys, &mail, &WAIT, &trust).unwrap();
    apply(&mut w, move_mark(&store.snapshot(), &keys, &WAIT, SetBy::Risky, &owner()).unwrap(), "the mark moves to risky");
    assert!(w.apply(Change::from_batch(judged, &stamp("late acceptance"))).is_err(), "the mark it was judged on moved");
    assert_eq!(may_accept_default(&WAIT, SetBy::Risky, &trust).unwrap_err().word, words::DEFAULT_NEEDS_OWNER);
}

/// A value fitted from runs (old FIX 6038): a project's fit is its own and never the vault's; a fit with no runs is no
/// fit; a fit never widens what the rows allow; a key with no order uses its fit at the fit's own slot.
#[test]
fn a_fitted_value_is_kept_per_slot_and_never_widens_the_value_in_force() {
    let (store, mut w, keys) = opened();
    let in_a = SlotId { key: CAP, place: project("a") };
    apply(&mut w, record_fit(&store.snapshot(), &keys, in_a.clone(), Value::Int(4), 3).unwrap(), "a fit in project a");
    let reader = at(&[(0, "a")]);
    assert_eq!(fitted_value(&store.snapshot(), &keys, &CAP, project("a"), &reader).unwrap().value, Value::Int(4));
    assert_eq!(fitted_value(&store.snapshot(), &keys, &CAP, SettingPlace::Vault, &ReadAt::vault()).unwrap().value, Value::Int(10), "never the vault's");
    apply(&mut w, record_fit(&store.snapshot(), &keys, in_a.clone(), Value::Int(50), 3).unwrap(), "a wider fit");
    assert_eq!(fitted_value(&store.snapshot(), &keys, &CAP, project("a"), &reader).unwrap().value, Value::Int(10), "a fit never widens");
    apply(&mut w, record_fit(&store.snapshot(), &keys, in_a, Value::Int(1), 0).unwrap(), "no runs of its own");
    assert_eq!(fitted_value(&store.snapshot(), &keys, &CAP, project("a"), &reader).unwrap().value, Value::Int(10));
    let model = SlotId { key: MODEL, place: SettingPlace::Vault };
    apply(&mut w, record_fit(&store.snapshot(), &keys, model, text("small"), 2).unwrap(), "a fit with no order");
    assert_eq!(fitted_value(&store.snapshot(), &keys, &MODEL, SettingPlace::Vault, &ReadAt::vault()).unwrap().value, text("small"));
    assert_eq!(record_fit(&store.snapshot(), &keys, SlotId { key: CAP, place: SettingPlace::Vault }, text("x"), 1).unwrap_err().word, words::WRONG_TYPE);
}

/// The vault's list of changes (draft.md chapter 2, item 4): a change of a value and a move of a mark each leave one
/// entry, in the change's own commit (SG8), saying from what to what, which way and under which Grant; who and when
/// are the commit's stamp. The same change made again from the same row is the same entry (SG17). An equal value still
/// writes its row, so the row becomes the caller's (old FIX SETTING-OWNER-EQUAL-VALUE-OVER-HOLDER-ROW).
#[test]
fn a_change_and_a_move_of_a_mark_each_leave_one_entry_in_the_list_of_changes() {
    let (store, mut w, keys) = marked();
    let entries = |store: &Store| -> Vec<ChangeRow> {
        store.snapshot().scan(&TABLE_CHANGE, b"").into_iter().map(|(_, r)| r.read_in_form().unwrap()).collect()
    };
    let after = Some(Value::Int(50));
    let of = value_change(&store.snapshot(), &keys, &CAP, SettingPlace::Vault, after.as_ref()).unwrap();
    assert_eq!(of, ChangeOf::Value { place: SettingPlace::Vault, from: None, to: after.clone(), direction: Direction::Loosens });
    let set_batch = set(&store.snapshot(), &keys, &CAP, SettingPlace::Vault, Value::Int(50)).unwrap();
    let with_entry = record_change(&store.snapshot(), &keys, set_batch, &CAP, of.clone(), Some(id("grant"))).unwrap();
    let again = record_change(&store.snapshot(), &keys, Batch::new(), &CAP, of.clone(), Some(id("grant"))).unwrap();
    let last_key = |b: &Batch| match b.wants.last() {
        Some(core_rows::store::Want::Put(d)) => Some(d.key.clone()),
        _ => None,
    };
    assert_eq!(last_key(&with_entry), last_key(&again), "the same change is the same entry");
    apply(&mut w, with_entry, "a loosening under a Grant");
    assert_eq!(entries(&store), vec![ChangeRow { key: CAP, of, under: Some(id("grant")) }]);
    assert!(!set(&store.snapshot(), &keys, &CAP, SettingPlace::Vault, Value::Int(50)).unwrap().is_empty(), "an equal value still writes");
    apply(&mut w, move_mark(&store.snapshot(), &keys, &GUARD, SetBy::Normal, &owner()).unwrap(), "the owner relaxes the guard's mark");
    assert!(entries(&store).contains(&ChangeRow { key: GUARD, of: ChangeOf::Mark { from: SetBy::Risky, to: SetBy::Normal }, under: None }));
}

/// Card T30, a rule across keys: two sources switched on by two valid acts break "at most one on", and the core reads
/// the broken combination as the strictest (both off), naming the rule; a key wider than its bound reads the meet; a rule
/// that holds changes nothing.
#[test]
fn a_broken_rule_across_keys_reads_as_the_strictest_and_names_the_rule() {
    use PlaceKind::*;
    const SOURCE_A: Name = Name::new("test.calendar.source_a");
    const SOURCE_B: Name = Name::new("test.calendar.source_b");
    const PER_LINE: Name = Name::new("test.line.cap");
    let mut all = decls();
    for k in [SOURCE_A, SOURCE_B] {
        all.push((CORE, KeyDecl::new(k, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter)));
    }
    all.push((CORE, KeyDecl::new(PER_LINE, Value::Int(5), Value::Int(0), CompareRule::SmallerIsStricter).at(&[Vault])));
    let keys = KeyTable::build(all).unwrap();
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    let one_source = RuleAcrossKeys { name: Name::new("test.one_calendar_source"), rule: AcrossKeys::AtMostOneOn(vec![SOURCE_A, SOURCE_B]) };
    let within = RuleAcrossKeys { name: Name::new("test.line_within_vault_cap"), rule: AcrossKeys::NoWiderThan { key: PER_LINE, than: CAP } };
    let rules = [one_source.clone(), within.clone()];
    let (values, broken) = values_under_rules(&store.snapshot(), &keys, &ReadAt::vault(), &rules).unwrap();
    assert!(broken.is_empty() && values[&PER_LINE].value == Value::Int(5), "rules that hold change nothing");
    set_now(&store, &mut w, &keys, &SOURCE_A, SettingPlace::Vault, Value::Bool(true));
    set_now(&store, &mut w, &keys, &SOURCE_B, SettingPlace::Vault, Value::Bool(true));
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(3));
    let (values, broken) = values_under_rules(&store.snapshot(), &keys, &ReadAt::vault(), &rules).unwrap();
    assert_eq!(broken, vec![one_source.name.clone(), within.name]);
    assert_eq!((values[&SOURCE_A].value.clone(), values[&SOURCE_B].value.clone()), (Value::Bool(false), Value::Bool(false)));
    assert_eq!((values[&PER_LINE].value.clone(), values[&PER_LINE].source), (Value::Int(3), Source::BrokenRule));
    assert_eq!(values[&CAP].value, Value::Int(3), "the bound itself is not moved");
    // A chain: A <= B <= C with 8, 10, 5. B reads 5 by the second rule, and the first is judged again against it.
    let (a, b, c) = (Name::new("test.chain.a"), Name::new("test.chain.b"), Name::new("test.chain.c"));
    let mut all = decls();
    for k in [&a, &b, &c] {
        all.push((CORE, KeyDecl::new(k.clone(), Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter).at(&[Vault])));
    }
    let keys = KeyTable::build(all).unwrap();
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    for (k, v) in [(&a, 8), (&b, 10), (&c, 5)] {
        set_now(&store, &mut w, &keys, k, SettingPlace::Vault, Value::Int(v));
    }
    let chain = [
        RuleAcrossKeys { name: Name::new("test.a_within_b"), rule: AcrossKeys::NoWiderThan { key: a.clone(), than: b.clone() } },
        RuleAcrossKeys { name: Name::new("test.b_within_c"), rule: AcrossKeys::NoWiderThan { key: b.clone(), than: c.clone() } },
    ];
    let (values, broken) = values_under_rules(&store.snapshot(), &keys, &ReadAt::vault(), &chain).unwrap();
    let read: Vec<Value> = [&a, &b, &c].iter().map(|k| values[*k].value.clone()).collect();
    assert_eq!(read, vec![Value::Int(5), Value::Int(5), Value::Int(5)], "every rule holds on the values read");
    assert_eq!(broken.len(), 2);
    // Two sources whose strictest is "on": the repair moves nothing, the rule still breaks, and the read is refused.
    let mut all = decls();
    for k in [SOURCE_A, SOURCE_B] {
        all.push((CORE, KeyDecl::new(k, Value::Bool(false), Value::Bool(true), CompareRule::TrueIsStricter)));
    }
    let keys = KeyTable::build(all).unwrap();
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    set_now(&store, &mut w, &keys, &SOURCE_A, SettingPlace::Vault, Value::Bool(true));
    set_now(&store, &mut w, &keys, &SOURCE_B, SettingPlace::Vault, Value::Bool(true));
    let refused = values_under_rules(&store.snapshot(), &keys, &ReadAt::vault(), &[one_source]).unwrap_err();
    assert_eq!(refused.word, words::DECLARATION_INVALID);
}

/// SG14: a crossing of a key whose default refuses no work is reported and refuses nothing; a key whose default
/// refuses work and names its carrier refuses; a value within the bound is no crossing.
#[test]
fn sg14_an_advisory_key_reports_a_crossing_and_refuses_nothing() {
    let keys = table();
    let wait = keys.require(&WAIT).unwrap();
    assert_eq!(crossing(wait, &Value::Int(60), &Value::Int(90)), None, "a longer wait is within a LargerIsStricter bound");
    let advisory = crossing(wait, &Value::Int(60), &Value::Int(10)).expect("a shorter wait crosses it");
    assert!(!advisory.refuses, "no carrier, no refusal: reported only");
    let cap = keys.require(&CAP).unwrap();
    assert!(crossing(cap, &Value::Int(10), &Value::Int(11)).is_some_and(|c| c.refuses), "a cap with its carrier refuses");
    assert_eq!(crossing(cap, &Value::Int(10), &Value::Int(10)), None);
}

#[test]
fn undo_send_is_one_core_key_off_by_default() {
    let keys = KeyTable::build(vec![(CORE, undo_send_window_key())]).expect("the undo-send key holds together");
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    assert_eq!(read(&store, &keys, &KEY_UNDO_SEND_WINDOW_MS, &ReadAt::vault()).value, Value::Int(0), "off by default");
    set_now(&store, &mut w, &keys, &KEY_UNDO_SEND_WINDOW_MS, SettingPlace::Vault, Value::Int(10_000));
    assert_eq!(read(&store, &keys, &KEY_UNDO_SEND_WINDOW_MS, &ReadAt::vault()).value, Value::Int(10_000));
}

// --- the properties of the order (SG12, SG13, SG17) ------------------------------------------------

mod order_properties {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    fn set_of(members: &BTreeSet<String>) -> Value {
        list(&members.iter().map(String::as_str).collect::<Vec<_>>())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        /// SG12: a set of any length fits its key; the same set with one entry repeated does not.
        #[test]
        fn sg12_a_set_is_refused_for_a_repeated_entry_never_for_its_length(
            members in prop::collection::btree_set("[a-z]{1,4}", 1..400),
        ) {
            let decl = KeyDecl::new(PATHS, list(&[]), list(&[]), CompareRule::SubsetIsStricter);
            prop_assert!(value_fits(&decl, &set_of(&members)));
            let mut repeated: Vec<Value> = members.iter().map(|m| text(m)).collect();
            repeated.push(repeated[0].clone());
            prop_assert!(!value_fits(&decl, &Value::List(repeated)));
        }

        /// The stored key (old FIX SETTING-SCOPE-RESERVED-ID-NOT-ROUND-TRIPPED): every slot's row key reads back as the
        /// same slot, so no row is stored that no reader decodes.
        #[test]
        fn a_slots_row_key_reads_back_as_the_same_slot(name in "[a-z]{1,8}(\\.[a-z_]{1,8}){0,2}", tag in 0u8..5, seed in any::<[u8; 8]>()) {
            let key = Name::parse(&name).unwrap();
            let i = Id::of(P, &[&seed]);
            let place = [SettingPlace::Vault, SettingPlace::Project(i), SettingPlace::Person(i), SettingPlace::Machine(i), SettingPlace::Item(i)][tag as usize];
            prop_assert_eq!(slot_of_row_key(&value_row_key(&key, &place)), Some(SlotId { key, place }));
        }

        /// SG3 and SG13 on the read: the vault's row replaces the default, looser or not; a row below only tightens; a
        /// missing row below falls through to the next source and displaces nothing.
        #[test]
        fn sg3_sg13_the_vaults_row_replaces_the_default_and_rows_below_only_tighten(
            vault in prop::option::of(0i64..100), project in prop::option::of(0i64..100), person in prop::option::of(0i64..100),
        ) {
            let (store, mut w, keys) = opened();
            if let Some(v) = vault { set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(v)); }
            if let Some(v) = project { set_now(&store, &mut w, &keys, &CAP, self::project("p"), Value::Int(v)); }
            if let Some(v) = person { set_now(&store, &mut w, &keys, &CAP, SettingPlace::Person(id("someone")), Value::Int(v)); }
            let reader = ReadAt { chain: chain(&[(0, "p")]), person: Some(id("someone")), ..ReadAt::vault() };
            let start = vault.unwrap_or(10);
            let expect = [Some(start), project, person].into_iter().flatten().min().unwrap();
            prop_assert_eq!(read(&store, &keys, &CAP, &reader).value, Value::Int(expect));
        }

        /// SG13 and SG17: whatever the rows, their meet is no wider than any of them, and meeting the same row
        /// again leaves the value as it was.
        #[test]
        fn sg13_sg17_a_meet_only_tightens_and_the_same_input_again_changes_nothing(
            a in prop::collection::btree_set("[a-c]", 0..4),
            b in prop::collection::btree_set("[a-c]", 0..4),
            x in any::<i64>(),
            y in any::<i64>(),
        ) {
            let cases = [
                (CompareRule::SubsetIsStricter, set_of(&a), set_of(&b)),
                (CompareRule::SupersetIsStricter, set_of(&a), set_of(&b)),
                (CompareRule::SmallerIsStricter, Value::Int(x), Value::Int(y)),
                (CompareRule::LargerIsStricter, Value::Int(x), Value::Int(y)),
            ];
            for (rule, a, b) in cases {
                let m = meet(rule, &a, &b).expect("a rule with a meet");
                prop_assert!(no_wider(rule, &m, &a) && no_wider(rule, &m, &b));
                prop_assert_eq!(meet(rule, &m, &b), Some(m.clone()));
            }
        }
    }
}

/// Two Owners set a key with no order on two machines, and no value is below both: the vault's row stays, reads
/// "in conflict", and the key's strictest value is in force, never the default (a cap switched on twice never reads
/// as no cap).
#[test]
fn a_conflict_with_no_common_value_keeps_its_row_and_reads_the_strictest() {
    let (store, mut w, keys) = opened();
    let acts = [
        act("m1", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("y"), vec![])]),
        act("m2", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("z"), vec![])]),
    ];
    let mut part = SettingPart::new();
    for a in &acts {
        fold(&mut part, a, &owner_proofs(), &keys).unwrap();
    }
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "projection");
    let in_force = read(&store, &keys, &MODEL, &ReadAt::vault());
    assert_eq!((in_force.value, in_force.standing), (text("none"), SlotStanding::Conflict));
}

/// SG-2: two writes of a key with no order that both replaced a clear conflict; the conflict keeps its row, "in
/// conflict", at the key's strictest, never the default the clear fell back to.
#[test]
fn a_conflict_whose_heads_last_agreed_on_a_clear_keeps_its_row() {
    let (store, mut w, keys) = opened();
    let acts = [
        act("set", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("x"), vec![])]),
        act("clear", vec![SlotWrite::clear(MODEL, SettingPlace::Vault, vec![id("set")])]),
        act("m1", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("y"), vec![id("clear")])]),
        act("m2", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("z"), vec![id("clear")])]),
    ];
    let mut part = SettingPart::new();
    for a in &acts {
        fold(&mut part, a, &owner_proofs(), &keys).unwrap();
    }
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "projection");
    let in_force = read(&store, &keys, &MODEL, &ReadAt::vault());
    assert_eq!((in_force.value, in_force.standing), (text("none"), SlotStanding::Conflict));
}

/// SG-2: a row in conflict, or one whose standing says it cannot be read, is not hidden by a healthy row elsewhere in
/// the chain: the read's standing is the worst of the rows that take part, and a row that cannot be read puts the
/// key's strictest in force.
#[test]
fn a_flagged_row_is_not_hidden_by_a_healthy_row_elsewhere_in_the_chain() {
    let (store, mut w, keys) = opened();
    let decl = keys.get(&CAP).unwrap().clone();
    let stored = |w: &mut WriteHandle, standing: SlotStanding| {
        let body = ValueRow { key: CAP, place: SettingPlace::Vault, value: RowValue::Set(Value::Int(10)), standing };
        apply(w, Batch::new().put(crate::row::value_draft(&decl, &body)), "a stored vault row");
    };
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Person(id("agent")), Value::Int(4));
    let reader = ReadAt { chain: chain(&[(0, "p")]), person: Some(id("agent")), machine: None, item: None, row: None };
    stored(&mut w, SlotStanding::Conflict);
    let cap = read(&store, &keys, &CAP, &reader);
    assert_eq!((cap.value, cap.standing), (Value::Int(4), SlotStanding::Conflict), "the conflict shows");
    stored(&mut w, SlotStanding::Unreadable);
    let cap = read(&store, &keys, &CAP, &reader);
    assert_eq!((cap.value, cap.standing), (Value::Int(0), SlotStanding::Unreadable), "the strictest is in force");
}

/// Card T30: a key whose absent value ("no cap") is the loosest end of its order. "No cap" is in force only where no
/// place sets a cap; any cap is stricter than it, a change to it is a loosening, and the absent value at the strictest
/// end is stricter than every value.
#[test]
fn the_absent_value_stands_at_the_end_of_the_order_its_key_declares() {
    let no_cap = KeyDecl::new(CAP, Value::Absent, Value::Int(0), CompareRule::SmallerIsStricter)
        .at(&[PlaceKind::Vault, PlaceKind::Person])
        .absent(AbsentEnd::Loosest, ValueType::Int);
    let keys = KeyTable::build(vec![(CORE, no_cap.clone())]).unwrap();
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    let reader = ReadAt { chain: chain(&[(0, "p")]), person: Some(id("agent")), machine: None, item: None, row: None };
    assert_eq!(read(&store, &keys, &CAP, &reader).value, Value::Absent, "no place sets a cap");
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Person(id("agent")), Value::Int(5));
    assert_eq!(read(&store, &keys, &CAP, &reader).value, Value::Int(5), "a cap below meets no cap above");
    assert_eq!(direction_under(&no_cap, None, &Value::Int(5), &Value::Absent), Direction::Loosens);
    let nothing = KeyDecl { absent: Some(AbsentEnd::Strictest), ..no_cap.clone() };
    assert_eq!(meet_of(&nothing, &Value::Int(5), &Value::Absent), Some(Value::Absent));
    assert!(!value_fits(&KeyDecl { absent: None, ..no_cap }, &Value::Absent), "a key that declares no absent value refuses it");
}

/// A risky key with no order: another value is "changed" in the list of changes and nothing on the taint line; it
/// stands relaxed only when the Owner moves its mark to normal.
#[test]
fn a_risky_key_with_no_order_is_relaxed_only_by_its_mark() {
    let mut all = decls();
    all.retain(|(_, d)| d.name != MODEL);
    all.push((CORE, KeyDecl::new(MODEL, text("local"), text("none"), CompareRule::NotComparable).at(&[PlaceKind::Vault]).risky()));
    let keys = KeyTable::build(all).unwrap();
    let (store, mut w) = Store::open_in_memory();
    apply(&mut w, first_commit(&keys), "first commit");
    let of = value_change(&store.snapshot(), &keys, &MODEL, SettingPlace::Vault, Some(&text("remote"))).unwrap();
    assert!(matches!(of, ChangeOf::Value { direction: Direction::Changed, .. }), "the list says changed");
    set_now(&store, &mut w, &keys, &MODEL, SettingPlace::Vault, text("remote"));
    assert!(relaxed_risky(&store.snapshot(), &keys).is_empty(), "nothing on the taint line");
    apply(&mut w, move_mark(&store.snapshot(), &keys, &MODEL, SetBy::Normal, &owner()).unwrap(), "relax the mark");
    let relaxed = relaxed_risky(&store.snapshot(), &keys);
    assert_eq!(relaxed.iter().map(|r| (r.key.clone(), r.mark_now_normal, r.value_looser)).collect::<Vec<_>>(), vec![(MODEL, true, false)]);
}

/// Card T2 (a Setting is never an end): a write of a risky key is judged against the key's mark among its own
/// ancestors. The Owner's move of the guard to normal, made at the same moment on another machine, does not make a
/// holder's write count, in either order of the fold; a write that saw the move counts by its proofs.
#[test]
fn a_write_is_judged_against_the_mark_at_its_own_parents_whatever_the_order_of_the_fold() {
    use core_rows::act::FoldRule;
    let (_, _, keys) = marked();
    let proofs = owner_proofs();
    let none_before = BTreeSet::new();
    let saw_move = BTreeSet::from([id("guard to normal")]);
    let owner = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &std::collections::BTreeMap::new(), rootings_batch: false };
    let holder_blind = SettingHanded { signer_is_owner: false, ..owner };
    let holder_after = SettingHanded { signer_is_owner: false, ancestors: &saw_move, ..owner };
    let relax = parts("guard to normal", ACT_MOVE_MARK, MarkMove { key: GUARD, to: SetBy::Normal }.encode());
    let off = act("guard off", vec![SlotWrite::set(GUARD, SettingPlace::Vault, &Value::Bool(false), vec![])]);
    let off = parts("guard off", off.kind, off.payload);
    let empty = SlotRead::Value(Value::Bool(true));
    let standing = |p: &SettingPart| p.read(&vault_slot(&GUARD), &keys, &empty).map(|r| r.1);
    let mut move_first = SettingPart::new();
    SettingFold.fold_act(&mut move_first, &relax, &owner).unwrap();
    SettingFold.fold_act(&mut move_first, &off, &holder_blind).unwrap();
    let mut write_first = SettingPart::new();
    SettingFold.fold_act(&mut write_first, &off, &holder_blind).unwrap();
    SettingFold.fold_act(&mut write_first, &relax, &owner).unwrap();
    assert_eq!(move_first, write_first, "the same part in either order");
    assert_eq!(standing(&move_first), Some(SlotStanding::Pending), "a proposal: the move was not among its parents");
    let mut saw = SettingPart::new();
    SettingFold.fold_act(&mut saw, &relax, &owner).unwrap();
    SettingFold.fold_act(&mut saw, &off, &holder_after).unwrap();
    assert_eq!(saw.read(&vault_slot(&GUARD), &keys, &empty), Some((SlotRead::Value(Value::Bool(false)), SlotStanding::Settled)));
}
