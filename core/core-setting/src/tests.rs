//! Tests of Setting: the invariants of step 3, 1.7 by id, and each move.

use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_rows::act::{ActParts, FoldRule};
use core_rows::scope::{Axis, Moment, Place};
use core_scope::ParentChain;
use core_rows::store::{Batch, Change, Draft, Stamp, View, Want};
use core_store::{Store, WriteHandle};
use std::collections::{BTreeMap, BTreeSet};
use core_scope::acts::Rosters;

#[path = "../tests/support/mod.rs"]
mod support;
use support::Settings;

mod body_read;
mod deep_value;
mod member;
mod projection_at_open;
mod rooting_batch;
mod shape;
mod row_act;
mod row_place;
mod one_judge;
mod parallel_proposal;
mod supplied_rule;
mod signed_line;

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
    KeyTable::build(decls().into_iter().chain(more.into_iter().map(|decl| (CORE, decl)))).unwrap()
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

#[test]
fn two_packs_proposing_the_same_key_have_distinct_rows() {
    let row = proposed_row_key(&CAP, &CORE);
    assert_eq!(row.table, TABLE_PROPOSED);
    assert_eq!(row.key, b"test.cap\0core");
    assert_ne!(row, proposed_row_key(&CAP, &GRANT));
    assert_ne!(row, proposed_row_key(&CORE, &CAP));
}

#[test]
fn a_set_may_be_empty_but_may_not_repeat_an_entry() {
    let keys = table();
    let paths = keys.require(&PATHS).unwrap();
    assert!(value_fits(paths, &list(&[])));
    assert!(value_fits(paths, &list(&["a", "b"])));
    assert!(!value_fits(paths, &list(&["a", "b", "a"])));
}

#[test]
fn the_key_table_orders_live_keys_and_keeps_retired_ones_findable() {
    let key = |name| KeyDecl::new(name, Value::Int(3), Value::Int(0), CompareRule::SmallerIsStricter);
    let retired = KeyDecl { retired: true, ..key(SWITCH) };
    let keys = KeyTable::build(vec![(CORE, key(WAIT)), (CORE, retired), (CORE, key(CAP))]).unwrap();
    let name = |d: &KeyDecl| d.name.clone();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys.iter().map(name).collect::<Vec<_>>(), [CAP, WAIT]);
    assert_eq!(keys.retired().map(name).collect::<Vec<_>>(), [SWITCH]);
    assert_eq!(keys.all().map(name).collect::<Vec<_>>(), [CAP, SWITCH, WAIT]);
    assert!(keys.require(&SWITCH).unwrap().retired);
}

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

// A set judged on an earlier view must not overwrite a tightening that landed after it.
#[test]
fn sg_3_a_set_judged_on_an_earlier_view_is_stale_when_the_row_has_moved() {
    let (store, mut w, keys) = opened();
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(30));
    let judged = store.snapshot();
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(3));
    let stale = set(&judged, &keys, &CAP, SettingPlace::Vault, Value::Int(20)).unwrap();
    let err = w.apply(Change::from_batch(stale, &stamp("late"))).unwrap_err();
    assert_eq!(err.word, core_rows::store::words::STALE);
}

// A clear judged on an earlier view must not delete a tightening that landed after it.
#[test]
fn sg_3_a_clear_judged_on_an_earlier_view_is_stale_when_the_row_has_moved() {
    let (store, mut w, keys) = opened();
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(30));
    let judged = store.snapshot();
    set_now(&store, &mut w, &keys, &CAP, SettingPlace::Vault, Value::Int(3));
    let stale = clear(&judged, &keys, &CAP, SettingPlace::Vault).unwrap();
    let err = w.apply(Change::from_batch(stale, &stamp("late"))).unwrap_err();
    assert_eq!(err.word, core_rows::store::words::STALE);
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

#[test]
fn a_family_key_holds_one_value_per_item_and_each_items_row_meets_the_vaults() {
    use SettingPlace::{Item, Vault};
    const LIMIT: Name = Name::new("test.line.cap_per_day");
    const MODE: Name = Name::new("test.line.model");
    let places = [PlaceKind::Vault, PlaceKind::Item];
    let keys = build_adding(vec![
        KeyDecl::new(LIMIT, Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter).at(&places),
        KeyDecl::new(MODE, text("local"), text("none"), CompareRule::NotComparable).at(&places),
    ]);
    let mut s = Settings::new(&keys);
    let (a, b) = (id("line a"), id("line b"));
    let check = |s: &Settings, n, source, other| {
        let value = s.read(LIMIT, &ReadAt::item(a));
        assert_eq!((value.value, value.source), (Value::Int(n), source));
        assert_eq!(s.read(LIMIT, &ReadAt::item(b)).value, Value::Int(other));
    };
    let after = s.store.snapshot().seq();
    s.set(LIMIT, Item(a), Value::Int(4));
    let entry = s.store.feed_since(after).pop().unwrap();
    assert_eq!(slot_of_row_key(&entry.key), Some(SlotId { key: LIMIT, place: Item(a) }));
    assert_eq!(Item(a).location(id("world")), core_rows::scope::Location::Vault);
    check(&s, 4, Source::Row(Item(a)), 10);
    s.set(LIMIT, Vault, Value::Int(2));
    check(&s, 2, Source::Row(Vault), 2);
    s.pin(LIMIT, Item(a), Value::Int(4));
    check(&s, 4, Source::Pin(Item(a)), 2);
    s.set(LIMIT, Item(a), Value::Int(3));
    check(&s, 3, Source::Row(Item(a)), 2);
    s.clear(LIMIT, Item(a));
    check(&s, 4, Source::Pin(Item(a)), 2);
    s.unpin(LIMIT, Item(a));
    check(&s, 2, Source::Row(Vault), 2);
    s.set(MODE, Item(b), text("remote"));
    assert_eq!(s.read(MODE, &ReadAt::item(b)).value, text("remote"));
    assert_eq!(s.read(MODE, &ReadAt::item(a)).value, text("local"));
    let denied = set(&s.store.snapshot(), &keys, &CAP, Item(a), Value::Int(1));
    assert_eq!(denied.unwrap_err().word, words::PLACE_NOT_ADMITTED);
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
}

fn owner_proofs() -> ActProofs {
    ActProofs { decider: Some(Actor::Person(id("owner"))), power_live: true, doubt: Doubt::None, kin: Kin::default() }
}
fn unproved() -> ActProofs {
    ActProofs { decider: None, power_live: false, doubt: Doubt::None, kin: Kin::default() }
}

fn act(name: &str, writes: Vec<SlotWrite>) -> ActParts {
    let kind = if writes.len() == 1 { ACT_SET } else { ACT_BATCH };
    parts(name, kind, SettingActPayload { writes }.encode())
}

fn owner_hand<'a>(keys: &'a KeyTable, proofs: &'a ActProofs) -> SettingHanded<'a> {
    static ANCESTORS: BTreeSet<Id> = BTreeSet::new();
    static ROWS: BTreeMap<Id, Name> = BTreeMap::new();
    SettingHanded {
        keys, proofs, signer_is_owner: true, owner_grants: &[],
        ancestors: &ANCESTORS, rows: &ROWS, rootings_batch: false,
    }
}

fn fold(part: &mut SettingPart, a: &ActParts, proofs: &ActProofs, keys: &KeyTable) -> Result<(), core_base::register::Refusal> {
    let handed = SettingHanded { signer_is_owner: false, ..owner_hand(keys, proofs) };
    SettingFold.fold_act(part, a, &handed)
}

fn vault_slot(key: &Name) -> SlotId {
    SlotId { key: key.clone(), place: SettingPlace::Vault }
}

const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];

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
fn a_signed_act_on_a_key_of_one_machine_or_of_another_kind_is_refused_and_changes_nothing() {
    let keys = table();
    let mut part = SettingPart::new();
    use SettingPlace::Vault;
    let install = SlotWrite::set(RESIDENCE, SettingPlace::Machine(id("m")), &text("partial"), vec![]);
    let value = |key, n| SlotWrite::set(key, Vault, &Value::Int(n), vec![]);
    let pair = act("s2", vec![value(CAP, 1), value(WAIT, 1)]);
    for (invalid, word) in [
        (act("i", vec![install]), words::INSTALL_KEY_DOES_NOT_TRAVEL),
        (parts("o", Name::new("grant.mint"), vec![]), words::NOT_A_SETTING_ACT),
        (parts("g", ACT_BATCH, vec![1, 2, 3]), words::ACT_UNREADABLE),
        (act("t", vec![value(CAP, 1), value(CAP, 2)]), words::ACT_UNREADABLE),
        (ActParts { kind: ACT_SET, ..pair }, words::ACT_UNREADABLE),
    ] {
        assert_eq!(fold(&mut part, &invalid, &owner_proofs(), &keys).unwrap_err().word, word);
        assert_eq!(part, SettingPart::new());
    }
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
    let rooting = parts("rooting", ACT_BATCH, payload.encode());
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

fn parts(name: &str, kind: Name, payload: Vec<u8>) -> ActParts {
    ActParts {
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
    let (store, mut w, keys) = marked();
    let rule = SettingFold;
    assert_eq!(rule.kinds(), ACT_KINDS);
    let proofs = owner_proofs();
    let owner = owner_hand(&keys, &proofs);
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
    rule.fold_act(&mut part, &write, &owner).unwrap();
    assert_eq!(part.heads(&vault_slot(&CAP)), vec![id("a write")]);
    // A key's power, key by key: the guard is risky again in a fresh part; a holder of the ordinary power who is not
    // the Owner writes a proposal, under the Owner's Grant that names it a full write; a normal key counts by the proofs.
    let names_guard = [OwnerGrant { grant: id("grant for the guard"), keys: vec![GUARD] }];
    let holder = SettingHanded { signer_is_owner: false, ..owner };
    let under_grant = SettingHanded { signer_is_owner: false, owner_grants: &names_guard, ..owner };
    let guard_off = |name: &str| act(name, vec![SlotWrite::set(GUARD, SettingPlace::Vault, &Value::Bool(false), vec![])]);
    let mut fresh = SettingPart::new();
    let off = guard_off("off by a holder");
    rule.fold_act(&mut fresh, &off, &holder).unwrap();
    let empty = SlotRead::Value(Value::Bool(true));
    assert_eq!(fresh.read(&vault_slot(&GUARD), &keys, &empty).map(|r| r.1), Some(SlotStanding::Pending), "a proposal");
    let mut fresh = SettingPart::new();
    let off = guard_off("off under the grant");
    rule.fold_act(&mut fresh, &off, &under_grant).unwrap();
    assert_eq!(fresh.read(&vault_slot(&GUARD), &keys, &empty), Some((SlotRead::Value(Value::Bool(false)), SlotStanding::Settled)));
    let cap = act("cap by a holder", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(2), vec![])]);
    rule.fold_act(&mut fresh, &cap, &holder).unwrap();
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
/// fit; on an ordinary key the fit stands, while on a risky ordered key a fit never widens what the rows allow; a key
/// with no order uses its fit at the fit's own slot.
#[test]
fn a_fitted_value_is_kept_per_slot_and_never_widens_the_value_in_force() {
    use SettingPlace::Vault;
    let keys = table();
    let mut s = Settings::new(&keys);
    let p = project("a");
    let reader = at(&[(0, "a")]);
    let fitted = |s: &Settings, key, place, at: &ReadAt| {
        fitted_value(&s.store.snapshot(), &keys, &key, place, at).unwrap().value
    };
    let fit = |s: &Settings, key, place, value, runs| {
        record_fit(&s.store.snapshot(), &keys, SlotId { key, place }, value, runs)
    };
    s.apply(fit(&s, CAP, p, Value::Int(4), 3).unwrap());
    assert_eq!(fitted(&s, CAP, p, &reader), Value::Int(4));
    assert_eq!(fitted(&s, CAP, Vault, &ReadAt::vault()), Value::Int(10));
    s.apply(fit(&s, CAP, p, Value::Int(50), 3).unwrap());
    assert_eq!(fitted(&s, CAP, p, &reader), Value::Int(10));
    s.pin(CAP, p, Value::Int(30));
    assert_eq!(fitted(&s, CAP, p, &reader), Value::Int(30));
    s.unpin(CAP, p);
    assert_eq!(fitted(&s, CAP, p, &reader), Value::Int(10));
    s.mark(CAP, SetBy::Risky);
    assert_eq!(fitted(&s, CAP, p, &reader), Value::Int(10));
    s.apply(fit(&s, CAP, p, Value::Int(1), 0).unwrap());
    assert_eq!(fitted(&s, CAP, p, &reader), Value::Int(10));
    s.apply(fit(&s, MODEL, Vault, text("small"), 2).unwrap());
    assert_eq!(fitted(&s, MODEL, Vault, &ReadAt::vault()), text("small"));
    assert_eq!(fit(&s, CAP, Vault, text("x"), 1).unwrap_err().word, words::WRONG_TYPE);
}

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
fn setting_place_circle_preserves_existing_bytes_and_meets_strictest() {
    use SettingPlace::*;
    let a = id("a");
    let original = table();
    let act = ActAt {
        place: &Place::whole_world(id("world")), actor: id("owner"),
        for_whom: id("owner"), machine: id("m"), row: None,
    };
    assert!(slot_fits(&act, &Circle(a)));
    assert!(!slot_fits(&ActAt { place: &store_place(&Project(a)), ..act }, &Circle(a)));
    let s = Settings::new(&original);
    let refused = set(&s.store.snapshot(), &original, &CAP, Circle(a), Value::Int(7));
    assert_eq!(refused.unwrap_err().word, words::PLACE_NOT_ADMITTED);

    let places = [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle];
    let scoped = |key: &Name| original.require(key).unwrap().clone().at(&places);
    let keys = KeyTable::build([
        (CORE, scoped(&CAP).risky()), (CORE, scoped(&WAIT)), (CORE, scoped(&MODEL)),
    ]).unwrap();
    let (scope, [home, left, right]) = circles();
    let mut s = Settings::new(&keys);
    let read = |s: &Settings, area, key| {
        let mut cx = circle_context(&scope, circle_area(area));
        cx.access = CircleAccess { visibility: true, inspect: true };
        cx.value_in_force(&s.store.snapshot(), &keys, &key, &circle_reader(area)).unwrap()
    };
    for (place, cap, wait, mode) in [(left, 7, 50, "x"), (right, 4, 30, "y"), (home, 2, 90, "z")] {
        s.set(CAP, place, Value::Int(cap));
        s.set(WAIT, place, Value::Int(wait));
        s.set(MODEL, place, text(mode));
    }
    let cap = read(&s, "work", CAP);
    assert_eq!((cap.value, cap.source), (Value::Int(4), Source::Row(right)));
    assert_eq!(read(&s, "home", CAP).value, Value::Int(2));
    let mode = read(&s, "work", MODEL);
    assert_eq!((mode.value, mode.source, mode.standing), (text("none"), Source::Conflict, SlotStanding::Conflict));
    let check_wait = |s: &Settings, value, source| {
        let wait = read(s, "work", WAIT);
        assert_eq!((wait.value, wait.source), (Value::Int(value), source));
    };
    check_wait(&s, 60, Source::Default);
    s.pin(WAIT, left, Value::Int(50));
    s.pin(WAIT, right, Value::Int(30));
    check_wait(&s, 50, Source::Pin(left));
    s.set(WAIT, left, Value::Int(55));
    check_wait(&s, 55, Source::Row(left));
    s.unpin(WAIT, left);
    s.unpin(WAIT, right);
    check_wait(&s, 60, Source::Default);
}

#[test]
fn value_bound_enforces_meet_one_of_no_wider_and_any() {
    use ValueBound::*;
    use supplied_rule::{POLICY, policy_table};
    let keys = policy_table();
    let policy = keys.require(&POLICY).unwrap();
    let supplied = keys.supplied(&POLICY);
    let mode = keys.require(&MODEL).unwrap();
    let local = text("local");
    let remote = text("remote");
    let allowed = OneOf(vec![local.clone(), text("offline")]);
    assert!(Meet.admits(mode, None, &local, &local));
    assert!(!Meet.admits(mode, None, &local, &remote));
    assert!(NoWiderThan(local.clone()).admits(mode, None, &remote, &local));
    assert!(!NoWiderThan(local.clone()).admits(mode, None, &remote, &remote));
    assert!(allowed.admits(mode, None, &local, &text("offline")));
    assert!(!allowed.admits(mode, None, &local, &remote));
    assert!(Any.admits(mode, None, &local, &remote));

    let cap = keys.require(&CAP).unwrap();
    proptest::proptest!(|(bound: i64, limit: i64, candidate: i64)| {
        let current = Value::Int(bound);
        let next = Value::Int(candidate);
        assert_eq!(Meet.admits(cap, None, &current, &next), candidate <= bound);
        let admits = |rule: ValueBound| rule.admits(policy, supplied, &current, &next);
        assert_eq!(admits(Meet), candidate >= bound);
        assert_eq!(admits(NoWiderThan(Value::Int(limit))), candidate >= limit);
        assert!(admits(OneOf(vec![Value::Int(candidate)])));
        assert_eq!(admits(OneOf(vec![Value::Int(limit)])), candidate == limit);
        assert!(admits(Any));
    });
}

#[test]
fn crossing_respects_supplied_order_for_ordered_never_merged() {
    use supplied_rule::{POLICY, policy_table};
    let keys = policy_table();
    let policy = keys.require(&POLICY).unwrap();
    let check = |observed| {
        crossing_under(policy, keys.supplied(&POLICY), &Value::Int(5), &Value::Int(observed))
    };
    assert_eq!(check(6), None);
    assert!(check(4).is_some());
}

mod order_properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn a_slots_row_key_reads_back_as_the_same_slot(name in "[a-z]{1,8}(\\.[a-z_]{1,8}){0,2}", seed in any::<[u8; 8]>()) {
            use SettingPlace::*;
            let (a, b) = (Id::of(P, &[&seed]), id("person"));
            let key = Name::parse(&name).unwrap();
            let places: [(SettingPlace, &[Id]); 8] = [
                (Vault, &[]), (Project(a), &[a]), (Person(a), &[a]), (Machine(a), &[a]),
                (Item(a), &[a]), (Row(a), &[a]), (PersonAtRow { row: a, person: b }, &[a, b]), (Circle(a), &[a]),
            ];
            for (tag, (place, ids)) in places.into_iter().enumerate() {
                // Postcard prefixes each id with its length. Row keys use the bare stored bytes.
                let mut wire = vec![tag as u8];
                prop_assert_eq!(postcard::to_allocvec(&place.kind()).unwrap(), wire.clone());
                let mut bytes = name.as_bytes().to_vec();
                bytes.extend([0, tag as u8]);
                for id in ids {
                    wire.push(33);
                    wire.extend(id.to_stored());
                    bytes.extend(id.to_stored());
                }
                prop_assert_eq!(postcard::to_allocvec(&place).unwrap(), wire);
                let row = value_row_key(&key, &place);
                let pin = pin_value_row_key(&key, &place);
                prop_assert_eq!(&row.key, &bytes);
                prop_assert_eq!(&pin.key, &[b"\0pin\0".as_slice(), &bytes].concat());
                let slot = Some(SlotId { key: key.clone(), place });
                prop_assert_eq!(slot_of_row_key(&row), slot.clone());
                prop_assert_eq!(pin_of_row_key(&pin), slot);
                prop_assert_eq!(pin_of_row_key(&row), None);
                prop_assert_eq!(slot_of_row_key(&pin), None);
            }
        }
    }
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

fn circle_keys(combination: Combination) -> KeyTable {
    use PlaceKind::{Circle, Person, Project, Vault};
    let places = [Vault, Circle, Project, Person];
    let cap = KeyDecl::new(CAP, Value::Int(100), Value::Int(0), CompareRule::SmallerIsStricter)
        .at(&places).combination(combination).risky();
    let mode = table().require(&MODEL).unwrap().clone().at(&places).risky();
    let switch = KeyDecl::new(SWITCH, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter).risky();
    KeyTable::build([(CORE, cap), (CORE, mode), (CORE, switch)]).unwrap()
}

fn circle_area(project: &str) -> Place {
    Place { project: Axis::One(id(project)), ..Place::whole_world(id("world")) }
}

fn circle(scope: &mut Rosters, place: Place, who: Id, when: u64) -> SettingPlace {
    use core_scope::{Actor, ActorKind, roles::RoomRoles, room::RoomRoster};
    let maker = Actor { who, kind: ActorKind::Human };
    let room = RoomRoster::make_at(place, RoomRoles::shipped(), &maker, Moment(when)).unwrap().roster;
    let slot = CircleRecord::of(id("vault"), &room, None).place();
    scope.rooms.insert(room.room(), room);
    slot
}

fn circles() -> (Rosters, [SettingPlace; 3]) {
    let mut scope = Rosters::default();
    let places = [("home", 1), ("work", 2), ("work", 3)].map(|(area, when)| {
        circle(&mut scope, circle_area(area), id("owner"), when)
    });
    (scope, places)
}

fn circle_context(scope: &Rosters, area: Place) -> ReadContext<'_> {
    ReadContext::new(Some(id("vault")), area, Some(id("owner")), scope)
}

fn circle_reader(project: &str) -> ReadAt {
    ReadAt { person: Some(id("owner")), ..at(&[(0, project)]) }
}

#[test]
fn p07_area_filtered_caps_stay_separate_and_same_area_meets_order_independently() {
    let (scope, [home, a, b]) = circles();
    let keys = circle_keys(Combination::GovernedAlternative { switch: SWITCH });
    let ordered = circle_keys(Combination::OrderedNeverMerged);
    for order in [[(a, 40), (b, 20)], [(b, 20), (a, 40)]] {
        let mut s = Settings::new(&keys);
        let cap = |s: &Settings, area, keys: &KeyTable| {
            circle_context(&scope, circle_area(area))
                .explain(&s.store.snapshot(), keys, &CAP, &circle_reader(area)).unwrap().effective
        };
        s.set(CAP, SettingPlace::Vault, Value::Int(100));
        s.set(CAP, home, Value::Int(6));
        for (index, (circle, limit)) in order.into_iter().enumerate() {
            s.set(CAP, circle, Value::Int(limit));
            assert_eq!(cap(&s, "home", &keys).value, Value::Int(6));
            let expected = if index == 0 { limit } else { 20 };
            assert_eq!(cap(&s, "work", &keys).value, Value::Int(expected));
        }
        assert_eq!(cap(&s, "work", &ordered).standing, SlotStanding::Conflict);
        s.set(SWITCH, SettingPlace::Vault, Value::Bool(true));
        assert_eq!(cap(&s, "work", &keys).value, Value::Int(40));
        s.set(CAP, project("parent"), Value::Int(12));
        let reader = ReadAt { chain: chain(&[(0, "work"), (1, "parent")]), ..circle_reader("work") };
        let cx = circle_context(&scope, circle_area("work"));
        let held = cx.explain(&s.store.snapshot(), &keys, &CAP, &reader).unwrap();
        assert_eq!(held.effective.value, Value::Int(12));
        assert_eq!(held.effective.source, Source::Row(project("parent")));
    }
}

#[test]
fn p07_preference_conflict_neutral_choices_and_circle_visibility_redaction() {
    let (store, mut w, _) = opened();
    let keys = circle_keys(Combination::StrictestWithinArea);
    let (scope, [_, a, b]) = circles();
    let person = id("owner");
    let area = circle_area("work");
    let mut cx = ReadContext::new(Some(id("vault")), area, Some(person), &scope);
    let reader = circle_reader("work");
    for (circle, mode) in [(a, "first"), (b, "second")] {
        set_now(&store, &mut w, &keys, &MODEL, circle, text(mode));
    }
    let result = cx
        .explain(&store.snapshot(), &keys, &MODEL, &reader)
        .unwrap();
    assert_eq!(result.effective.source, Source::Conflict);
    assert_eq!(result.effective.value, text("none"));
    let choices = result.conflict.unwrap();
    assert_eq!(choices.for_person, Some(SettingPlace::Person(person)));
    assert_eq!(choices.for_scope, Some(project("work")));
    for (target, mode) in [(choices.for_scope, "both"), (choices.for_person, "just me")] {
        set_now(&store, &mut w, &keys, &MODEL, target.unwrap(), text(mode));
        let settled = cx
            .explain(&store.snapshot(), &keys, &MODEL, &reader)
            .unwrap();
        assert!(settled.conflict.is_none());
        assert_eq!(settled.effective.value, text(mode));
        assert_eq!(settled.sources, [Source::Row(target.unwrap())]);
    }
    set_now(&store, &mut w, &keys, &CAP, a, Value::Int(5));
    for visibility in [false, true] {
        for inspect in [false, true] {
            cx.access = CircleAccess {
                visibility,
                inspect,
            };
            let result = cx.explain(&store.snapshot(), &keys, &CAP, &reader).unwrap();
            assert_eq!((result.area, result.effective.value), (area, Value::Int(5)));
            let expected = if visibility && inspect {
                Source::Row(a)
            } else {
                Source::HiddenCircle
            };
            assert_eq!(result.effective.source, expected);
            assert_eq!(result.sources, [expected, Source::Default]);
        }
    }
}

#[test]
fn p07_policy_seed_authorized_override_and_unauthorized_attempt_evidence() {
    let (store, mut w, _) = opened();
    let keys = circle_keys(Combination::GovernedAlternative { switch: SWITCH });
    let (scope, [_, a, b]) = circles();
    let actor = id("owner");
    let mut cx = ReadContext::new(Some(id("vault")), circle_area("work"), Some(actor), &scope);
    let reader = circle_reader("work");
    let explain = |cx: &ReadContext<'_>, key: &Name| {
        cx.explain(&store.snapshot(), &keys, key, &reader).unwrap()
    };
    assert_eq!(explain(&cx, &CAP).effective.source, Source::Default);
    let grants = [OwnerGrant {
        grant: id("grant"),
        keys: vec![CAP, SWITCH, MODEL],
    }];
    let allowed = Caller {
        is_owner: false,
        owner_grants: &grants,
    };
    let refused = Caller {
        is_owner: false,
        owner_grants: &[],
    };
    let change = |w: &mut WriteHandle, caller, key: &Name, slot, value| {
        let mark = mark_in_force(&store.snapshot(), &keys, key).unwrap();
        let verdict = may_change(key, mark, &caller)?;
        set_now(&store, w, &keys, key, slot, value);
        Ok::<_, core_base::register::Refusal>(verdict)
    };
    for (peer, limit, mode) in [(a, 4, "one"), (b, 7, "two")] {
        change(&mut w, owner(), &CAP, peer, Value::Int(limit)).unwrap();
        change(&mut w, owner(), &MODEL, peer, text(mode)).unwrap();
    }
    assert_eq!(explain(&cx, &CAP).effective.value, Value::Int(4));
    assert_eq!(explain(&cx, &CAP).alternative, None);
    assert!(explain(&cx, &MODEL).conflict.is_some());
    for (key, slot, value) in [
        (CAP, a, Value::Int(3)),
        (SWITCH, SettingPlace::Vault, Value::Bool(true)),
        (MODEL, project("work"), text("together")),
    ] {
        let before = explain(&cx, &key);
        let denied = change(&mut w, refused, &key, slot, value.clone()).unwrap_err();
        assert_eq!(denied.word, words::RISKY_NEEDS_OWNER);
        assert_eq!(explain(&cx, &key), before);
        let proof = change(&mut w, allowed, &key, slot, value).unwrap();
        assert_eq!(proof, MayChange::UnderOwnerGrant(id("grant")));
        assert_ne!(explain(&cx, &key), before);
    }
    let cap = explain(&cx, &CAP);
    assert_eq!(cap.effective.value, Value::Int(7));
    assert_eq!(cap.alternative, Some(SWITCH));
    assert_eq!(cap.effective.source, Source::HiddenCircle);
    assert_eq!(
        explain(&cx, &MODEL).effective.source,
        Source::Row(project("work"))
    );
    let inspect = core_decls::grant::powers::READ;
    for (powers, expected) in [
        ([inspect.clone(), MODEL], Source::HiddenCircle),
        ([inspect, CIRCLE_VISIBILITY], Source::Row(b)),
    ] {
        cx.access = CircleAccess::admitted(|power| powers.contains(power));
        assert_eq!(explain(&cx, &CAP).effective.source, expected);
    }
}

#[test]
fn late_subjects_use_only_the_proved_role_and_round_trip_with_the_combination() {
    use core_rows::form::{decode, encode};
    let (store, mut w, keys) = opened();
    let (scope, [_, a, _]) = circles();
    let reader = circle_reader("work");
    let area = circle_area("work");
    let row = store.snapshot().get(&default_row_key(&CAP)).unwrap();
    let audience = core_decls::grant::Holder::person(id("owner"));
    for role in [
        SubjectRole::Acting,
        SubjectRole::Audience,
        SubjectRole::Contributor,
    ] {
        let decl = keys
            .require(&CAP)
            .unwrap()
            .clone()
            .at(&[PlaceKind::Circle])
            .subject(role)
            .combination(Combination::StrictestWithinArea);
        assert_eq!(decode::<KeyDecl>(&encode(&decl).unwrap()).unwrap(), decl);
        let roles = KeyTable::build([(CORE, decl)]).unwrap();
        set_now(&store, &mut w, &roles, &CAP, a, Value::Int(1));
        let read = |context: ReadContext<'_>| {
            context
                .value_in_force(&store.snapshot(), &roles, &CAP, &reader)
                .unwrap()
                .value
        };
        let context = |actor| ReadContext::new(Some(id("vault")), area, Some(actor), &scope);
        assert_eq!(read(context(id("other"))), Value::Int(10));
        let proved = match role {
            SubjectRole::Acting => context(id("owner")),
            SubjectRole::Audience => context(id("other")).for_audience(&audience),
            SubjectRole::Contributor => context(id("other")).contributed_by(&row),
        };
        assert_eq!(read(proved), Value::Int(1));
    }
}

#[test]
fn p07_ordered_never_merged_below_vault_conflicts_and_owner_overrules_grant() {
    let keys = circle_keys(Combination::OrderedNeverMerged);
    let scope = Rosters::default();
    let cx = circle_context(&scope, circle_area("work"));
    let reader = circle_reader("work");
    let proofs = owner_proofs();
    let cap = |name, place, n| act(name, vec![SlotWrite::set(CAP, place, &Value::Int(n), vec![])]);
    for slot in [project("work"), SettingPlace::Person(id("owner"))] {
        let mut s = Settings::new(&keys);
        let mut part = SettingPart::new();
        let handed = owner_hand(&keys, &proofs);
        for signed in [cap("vault", SettingPlace::Vault, 100), cap("a", slot, 5), cap("b", slot, 10)] {
            SettingFold.fold_act(&mut part, &signed, &handed).unwrap();
        }
        s.apply(projection(&s.store.snapshot(), &part, &keys));
        let view = s.store.snapshot();
        let row: ValueRow = view.get(&value_row_key(&CAP, &slot)).unwrap().read().unwrap();
        assert_eq!(row.value, RowValue::Set(Value::Int(0)));
        assert_eq!(row.standing, SlotStanding::Conflict);
        let got = cx.explain(&view, &keys, &CAP, &reader).unwrap().effective;
        assert_eq!(got.value, Value::Int(0));
        assert_eq!((got.standing, got.source), (SlotStanding::Conflict, Source::Conflict));
    }

    const RULE: Name = Name::new("test.p07_ordered_rule");
    let rule = SuppliedRule {
        no_wider: |a, b| matches!((a.as_int(), b.as_int()), (Some(a), Some(b)) if a <= b),
        check: |_, _, _| Ok(()),
        check_signed: None,
    };
    let guarded = keys.require(&CAP).unwrap().clone()
        .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]).supplied_rule(RULE);
    assert!(guarded.rule.has_meet());
    let guarded_keys = KeyTable::build_with([(CORE, guarded)], [(CORE, RULE, rule)]).unwrap();
    let slot = project("work");
    let (owner, holder) = (cap("owner", slot, 20), cap("grant", slot, 10));
    let grants = [OwnerGrant { grant: id("owner grant"), keys: vec![CAP] }];
    let full = owner_hand(&guarded_keys, &proofs);
    let under_grant = SettingHanded { signer_is_owner: false, owner_grants: &grants, ..full };
    let pair = [(&owner, &full), (&holder, &under_grant)];
    for order in [pair, [pair[1], pair[0]]] {
        let mut s = Settings::new(&guarded_keys);
        let mut part = SettingPart::new();
        for (signed, handed) in order {
            SettingFold.fold_act(&mut part, signed, handed).unwrap();
        }
        let slot_id = SlotId { key: CAP, place: slot };
        let got = part.read(&slot_id, &guarded_keys, &SlotRead::NoRow).unwrap();
        assert_eq!(got, (SlotRead::Value(Value::Int(20)), SlotStanding::Settled));
        s.apply(projection(&s.store.snapshot(), &part, &guarded_keys));
        let explained = cx.explain(&s.store.snapshot(), &guarded_keys, &CAP, &reader).unwrap();
        assert_eq!(explained.effective.value, Value::Int(20));
        assert_eq!(explained.effective.standing, SlotStanding::Settled);
        assert_eq!(explained.effective.source, Source::Row(slot));
    }
}

#[test]
fn p07_preference_conflict_omits_wider_vault_scope_when_circles_disagree() {
    use PlaceKind::{Circle, Machine, Person, Project, Vault};
    const SHARED: Name = Name::new("test.circle");
    const LOCAL: Name = Name::new("test.circle_project");
    const PERSONAL: Name = Name::new("test.circle_person");
    const DEVICE: Name = Name::new("test.device");
    let mode = |key, places: &[PlaceKind]| {
        (CORE, KeyDecl::new(key, text("local"), text("none"), CompareRule::NotComparable).at(places))
    };
    let keys = KeyTable::build([
        mode(SHARED, &[Vault, Circle]),
        mode(LOCAL, &[Vault, Project, Circle]),
        mode(PERSONAL, &[Vault, Person, Circle]),
        mode(DEVICE, &[Vault, Project, Person, Machine]),
    ]).unwrap();
    let person = id("owner");
    let target = SettingPlace::Person(person);
    let whole = Place::whole_world(id("world"));
    let work = circle_area("work");
    let reader = circle_reader("work");
    let world_reader = ReadAt { person: Some(person), ..ReadAt::vault() };
    let (scope, [_, left, right]) = circles();
    let mut general = Rosters::default();
    let world = [10, 11].map(|t| circle(&mut general, whole, person, t));
    let mut s = Settings::new(&keys);
    for (key, scope, area, at, peers, for_person) in [
        (SHARED, &scope, work, &reader, [left, right], None),
        (LOCAL, &general, whole, &world_reader, world, None),
        (PERSONAL, &general, whole, &world_reader, world, Some(target)),
    ] {
        let cx = circle_context(scope, area);
        s.set(key.clone(), peers[0], text("first"));
        s.set(key.clone(), peers[1], text("second"));
        let result = cx.explain(&s.store.snapshot(), &keys, &key, at).unwrap();
        assert_eq!(result.effective.standing, SlotStanding::Conflict);
        assert_eq!(result.conflict, Some(PreferenceConflict { for_person, for_scope: None }));
        if let Some(slot) = for_person {
            s.set(key.clone(), slot, text("settled"));
            let resolved = cx.explain(&s.store.snapshot(), &keys, &key, at).unwrap();
            assert!(resolved.conflict.is_none());
            assert_eq!(resolved.effective.standing, SlotStanding::Settled);
            assert_eq!(resolved.effective.value, text("settled"));
        }
    }

    let mut signed = Settings::new(&keys);
    let mut part = SettingPart::new();
    let proofs = owner_proofs();
    let handed = owner_hand(&keys, &proofs);
    let machine = id("device");
    let device = SettingPlace::Machine(machine);
    let mut put = |name, key, slot, value, seen| {
        let a = act(name, vec![SlotWrite::set(key, slot, &text(value), seen)]);
        SettingFold.fold_act(&mut part, &a, &handed).unwrap();
    };
    for (key, left, right) in [(LOCAL, "L1", "L2"), (SHARED, "S1", "S2")] {
        put(left, key.clone(), SettingPlace::Vault, "v1", vec![]);
        put(right, key, SettingPlace::Vault, "v2", vec![]);
    }
    put("base", DEVICE, device, "m0", vec![]);
    put("d1", DEVICE, device, "m1", vec![id("base")]);
    put("d2", DEVICE, device, "m2", vec![id("base")]);
    signed.apply(projection(&signed.store.snapshot(), &part, &keys));
    let machine_reader = ReadAt { machine: Some(machine), ..reader.clone() };
    let empty = Rosters::default();
    for (key, area, at, for_scope) in [
        (LOCAL, whole, &world_reader, Some(SettingPlace::Vault)),
        (LOCAL, work, &reader, Some(project("work"))),
        (SHARED, work, &reader, Some(SettingPlace::Vault)),
        (DEVICE, work, &machine_reader, None),
    ] {
        let cx = circle_context(&empty, area);
        let result = cx.explain(&signed.store.snapshot(), &keys, &key, at).unwrap();
        assert_eq!(result.effective.standing, SlotStanding::Conflict);
        assert_eq!(result.conflict, Some(PreferenceConflict { for_person: None, for_scope }));
    }
}

#[test]
fn p07_omitted_subject_on_circle_key_reads_at_person_not_actor() {
    use core_rows::store::RowKey;
    use PlaceKind::{Circle, Person, PersonAtRow, Project, Row, Vault};
    const OMITTED: Name = Name::new("test.subject_omitted");
    const ACTING: Name = Name::new("test.subject_acting");
    const KIND: Name = Name::new("test.row_kind");
    let limit = |key| {
        KeyDecl::new(key, Value::Int(100), Value::Int(0), CompareRule::SmallerIsStricter)
            .at(&[Vault, Circle, Project, Person, Row, PersonAtRow])
            .rows_of(&[KIND]).risky()
    };
    let keys = KeyTable::build([
        (CORE, limit(OMITTED)), (CORE, limit(ACTING).subject(SubjectRole::Acting)),
    ]).unwrap();
    let mut s = Settings::new(&keys);
    let area = circle_area("work");
    let (target, agent) = (id("target"), id("agent"));
    let mut scope = Rosters::default();
    let for_target = circle(&mut scope, area, target, 20);
    let for_agent = circle(&mut scope, area, agent, 21);
    let reader = ReadAt { person: Some(target), ..at(&[(0, "work")]) };
    let row = RowKey::new(KIND, b"row".to_vec());
    s.apply(Batch::new().put(Draft::new(row.clone(), KIND, area, b"row".to_vec())));
    let held = s.store.snapshot().get(&row);
    let row = row_place(&KIND, &row, held.as_ref(), None).unwrap();
    let slot = |who| row.slot(keys.require(&OMITTED).unwrap(), Some(who)).unwrap();
    let (target_slot, actor_slot) = (slot(target), slot(agent));
    let row_reader = ReadAt { row: Some(row), ..reader.clone() };

    for (at, left, right, low, high) in [
        (&reader, for_target, for_agent, 15, 80),
        (&reader, SettingPlace::Person(target), SettingPlace::Person(agent), 5, 50),
        (&row_reader, target_slot, actor_slot, 3, 40),
    ] {
        for key in [OMITTED, ACTING] {
            s.set(key.clone(), left, Value::Int(low));
            s.set(key, right, Value::Int(high));
        }
        for (key, who, expected, source) in [
            (OMITTED, Some(agent), low, Some(left)),
            (OMITTED, None, low, Some(left)),
            (ACTING, Some(agent), high, Some(right)),
            (ACTING, None, 100, None),
        ] {
            let mut cx = ReadContext::new(Some(id("vault")), area, who, &scope);
            cx.access = CircleAccess { visibility: true, inspect: true };
            let view = s.store.snapshot();
            let got = cx.explain(&view, &keys, &key, at).unwrap().effective;
            assert_eq!(got, cx.value_in_force(&view, &keys, &key, at).unwrap());
            assert_eq!(got.value, Value::Int(expected));
            assert_eq!(got.source, source.map_or(Source::Default, Source::Row));
        }
    }
}

#[test]
fn pin_wire_storage_fold_rooting_unordered_and_decode_args() {
    use WriteMode::{Pin, Value as Ordinary};
    let place = project("p1");
    let sv = SlotValue { key: CAP, place, value: Value::Int(42) };
    let slot = Slot { key: CAP, place };
    let proof = GovernanceProof::Vote { version: id("v1") };
    let base = postcard::to_allocvec(&sv).unwrap();
    for (bytes, auth, mode) in [
        (base.clone(), None, Ordinary),
        (postcard::to_allocvec(&sv.clone().with_mode(Pin)).unwrap(), None, Pin),
        (postcard::to_allocvec(&(&sv, Ordinary)).unwrap(), None, Ordinary),
        (postcard::to_allocvec(&(&sv, &proof)).unwrap(), Some(&proof), Ordinary),
        (postcard::to_allocvec(&(&sv, &proof, Pin)).unwrap(), Some(&proof), Pin),
    ] {
        let (value, actual, kind) = decode_write_args::<SlotValue>(&bytes).unwrap();
        assert_eq!((&value, actual.as_ref(), kind), (&sv, auth, mode));
    }
    let bytes = postcard::to_allocvec(&slot.clone().with_mode(Pin)).unwrap();
    assert_eq!(decode_write_args::<Slot>(&bytes).unwrap(), (slot, None, Pin));
    for tail in [&[2u8][..], &[0x80, 0], &[0, 0], &[1, 0], &[0xff, 0xff]] {
        let bytes = [base.as_slice(), tail].concat();
        assert!(decode_write_args::<SlotValue>(&bytes).is_err(), "bad tail {tail:?}");
    }

    let pin = pin_value_row_key(&CAP, &place);
    let cap = SlotId { key: CAP, place };
    let keys = table();
    let mut s = Settings::new(&keys);
    s.set(MODEL, SettingPlace::Vault, text("vault"));
    s.set(MODEL, place, text("p1-val"));
    s.pin(MODEL, place, text("p1-pin"));
    let parent = at(&[(0, "p1")]);
    let p = s.read(MODEL, &parent);
    assert_eq!((p.value, p.source), (text("p1-pin"), Source::Pin(place)));
    s.set(MODEL, project("c1"), text("c1-val"));
    let c = s.read(MODEL, &at(&[(0, "c1"), (1, "p1")]));
    assert_eq!((c.value, c.source), (text("c1-val"), Source::Row(project("c1"))));
    s.pin(MODEL, project("p2"), text("p2-pin"));
    let conflict = s.read(MODEL, &at(&[(0, "c2"), (1, "p1"), (1, "p2")]));
    assert_eq!(conflict.value, text("none"));
    assert_eq!((conflict.source, conflict.standing), (Source::Conflict, SlotStanding::Conflict));

    s.set(CAP, place, Value::Int(5));
    s.pin(CAP, place, Value::Int(25));
    let root = rooting_payload(&s.store.snapshot(), &keys);
    for is_pin in [false, true] {
        assert!(root.writes.iter().any(|w| w.key == CAP && w.place == place && w.value.is_pin() == is_pin));
    }
    let mut part = SettingPart::new();
    let proofs = owner_proofs();
    let handed = SettingHanded { rootings_batch: true, ..owner_hand(&keys, &proofs) };
    let batch = parts("root-batch", ACT_BATCH, root.encode());
    SettingFold.fold_act(&mut part, &batch, &handed).unwrap();
    let settled = |n| Some((SlotRead::Value(Value::Int(n)), SlotStanding::Settled));
    assert_eq!(part.read(&cap, &keys, &SlotRead::NoRow), settled(5));
    assert_eq!(part.read_pin(&cap, &keys), settled(25));

    let ana = id("ana");
    let own = SlotId { key: CAP, place: SettingPlace::Person(ana) };
    let no_power = ActProofs { decider: Some(Actor::Person(ana)), ..unproved() };
    let proposal = act("own-pin-no-power", vec![SlotWrite::pin_set(CAP, own.place, &Value::Int(999), vec![])]);
    fold(&mut part, &proposal, &no_power, &keys).unwrap();
    assert_eq!(part.read_pin(&own, &keys), Some((SlotRead::NoRow, SlotStanding::Pending)));

    s.apply(Batch::new().put(Draft::new(pin, KIND_VALUE, store_place(&place), vec![0xff])));
    let bad = s.read(CAP, &parent);
    assert_eq!(bad.value, Value::Int(0));
    assert_eq!((bad.source, bad.standing), (Source::Unreadable(Some(place)), SlotStanding::Unreadable));
}

mod replay_properties {
    use super::*;
    use SettingPlace::Vault;
    use proptest::prelude::*;
    use proptest::test_runner::RngSeed;

    fn int(value: i64) -> SlotRead {
        SlotRead::Value(Value::Int(value))
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            rng_seed: RngSeed::Fixed(0x5347_2301),
            ..ProptestConfig::default()
        })]

        #[test]
        fn historical_meet_ignores_unseen_siblings_and_a_later_resolution(
            branches in prop::collection::vec((1i64..1000, any::<bool>()), 2..7),
            resolution in 1i64..1000,
        ) {
            let keys = table();
            let mut part = SettingPart::new();
            let slot = vault_slot(&CAP);
            let mut history = BTreeSet::new();
            let mut all = Vec::new();
            let mut visible = Vec::new();
            for (i, (n, seen)) in branches.into_iter().enumerate() {
                let branch = act(&format!("branch-{i}"), vec![SlotWrite::set(CAP, Vault, &Value::Int(n), vec![])]);
                fold(&mut part, &branch, &owner_proofs(), &keys).unwrap();
                all.push(branch.id);
                if seen {
                    history.insert(branch.id);
                    visible.push(n);
                }
            }
            all.sort();
            let end = act("resolve", vec![SlotWrite::set(CAP, Vault, &Value::Int(resolution), all)]);
            fold(&mut part, &end, &owner_proofs(), &keys).unwrap();
            prop_assert_eq!(part.heads(&slot), vec![end.id]);
            prop_assert_eq!(part.read(&slot, &keys, &int(10)), Some((int(resolution), SlotStanding::Settled)));
            let old = part.read_among(&slot, &keys, &int(10), &history).unwrap();
            let standing = if history.is_empty() { SlotStanding::Empty } else { SlotStanding::Settled };
            let expected = int(visible.into_iter().min().unwrap_or(10));
            prop_assert_eq!(old, (expected, standing, history.into_iter().collect::<Vec<_>>()));
        }

        #[test]
        fn incomparable_siblings_replay_to_their_agreement_or_common_ancestor(
            base in 0u16..1000, left in 0u8..4, right in 0u8..4, order in 0usize..6,
        ) {
            let keys = table();
            let mut part = SettingPart::new();
            let set_model = |value: &str, seen| SlotWrite::set(MODEL, Vault, &text(value), seen);
            let original = format!("base-{base}");
            let choices = ["a", "b", "c", "d"];
            let a = choices[left as usize];
            let b = choices[right as usize];
            let acts = [
                act("base", vec![set_model(&original, vec![])]),
                act("left", vec![set_model(a, vec![id("base")])]),
                act("right", vec![set_model(b, vec![id("base")])]),
            ];
            for i in ORDERS[order] {
                fold(&mut part, &acts[i], &owner_proofs(), &keys).unwrap();
            }
            let expected = if a == b { (text(a), SlotStanding::Settled) } else { (text(&original), SlotStanding::Conflict) };
            let slot = vault_slot(&MODEL);
            prop_assert_eq!(part.read(&slot, &keys, &SlotRead::NoRow), Some((SlotRead::Value(expected.0), expected.1)));
            let once = part.clone();
            for item in acts.iter().rev() {
                fold(&mut part, item, &owner_proofs(), &keys).unwrap();
            }
            prop_assert_eq!(part, once);
        }

        #[test]
        fn recount_moves_every_slot_of_a_batch_and_replay_is_not_a_recount(
            cap in 1i64..1000, wait in 1i64..1000,
            decisions in prop::collection::vec(any::<bool>(), 1..7),
        ) {
            let keys = table();
            let mut part = SettingPart::new();
            let pair = |name, c, w, seen: Vec<Id>| act(name, vec![
                SlotWrite::set(CAP, Vault, &Value::Int(c), seen.clone()),
                SlotWrite::set(WAIT, Vault, &Value::Int(w), seen),
            ]);
            let first = pair("first", 7, 70, vec![]);
            let next = pair("next", cap, wait, vec![first.id]);
            fold(&mut part, &first, &owner_proofs(), &keys).unwrap();
            fold(&mut part, &next, &unproved(), &keys).unwrap();
            for accept in [false, true].into_iter().chain(decisions) {
                let (proofs, opposite, standing) = if accept {
                    (owner_proofs(), unproved(), SlotStanding::Settled)
                } else {
                    (unproved(), owner_proofs(), SlotStanding::Pending)
                };
                recount(&mut part, &next.id, &proofs, &keys).unwrap();
                fold(&mut part, &next, &opposite, &keys).unwrap();
                for (key, old, new) in [(CAP, 7, cap), (WAIT, 70, wait)] {
                    let slot = vault_slot(&key);
                    prop_assert_eq!(part.heads(&slot), vec![next.id]);
                    let read = part.read(&slot, &keys, &SlotRead::NoRow).unwrap();
                    prop_assert_eq!(read, (int(if accept { new } else { old }), standing));
                }
            }
        }

        #[test]
        fn projecting_interleaved_sets_and_clears_reaches_a_fixed_point(
            steps in prop::collection::vec((0usize..2, prop::option::of(0u16..1000)), 2..7),
        ) {
            let (store, mut writer, keys) = opened();
            let mut part = SettingPart::new();
            let places = [Vault, project("P")];
            let mut heads = [None, None];
            let mut values = [None, None];
            for (i, (p, n)) in steps.into_iter().enumerate() {
                let seen = heads[p].into_iter().collect();
                values[p] = n.map(|x| text(&format!("model-{x}")));
                let write = match &values[p] {
                    Some(v) => SlotWrite::set(MODEL, places[p], v, seen),
                    None => SlotWrite::clear(MODEL, places[p], seen),
                };
                let change = act(&format!("step-{i}"), vec![write]);
                fold(&mut part, &change, &owner_proofs(), &keys).unwrap();
                heads[p] = Some(change.id);
                apply(&mut writer, projection(&store.snapshot(), &part, &keys), "project");
                prop_assert!(projection(&store.snapshot(), &part, &keys).is_empty());
                let actual = read(&store, &keys, &MODEL, &at(&[(0, "P")]));
                let expected = match &values {
                    [_, Some(v)] => (v.clone(), Source::Row(places[1])),
                    [Some(v), None] => (v.clone(), Source::Row(Vault)),
                    _ => (text("local"), Source::Default),
                };
                prop_assert_eq!((actual.value, actual.source), expected);
            }
        }

        // An empty clear has no delete to write but still guards the whole batch.
        #[test]
        fn concurrent_set_invalidates_a_batch_guarded_by_an_empty_clear(
            cap in 1i64..1000, wait in 61i64..1000, clear_first in any::<bool>(),
        ) {
            let (store, mut writer, keys) = opened();
            let place = project("P");
            let view = store.snapshot();
            let guard = clear(&view, &keys, &CAP, place).unwrap();
            let update = set(&view, &keys, &WAIT, Vault, Value::Int(wait)).unwrap();
            let batch = if clear_first { guard.and(update) } else { update.and(guard) };
            set_now(&store, &mut writer, &keys, &CAP, place, Value::Int(cap));
            let err = writer.apply(Change::from_batch(batch, &stamp("late"))).unwrap_err();
            prop_assert_eq!(err.word, core_rows::store::words::STALE);
            let after = store.snapshot();
            prop_assert!(after.get(&value_row_key(&WAIT, &Vault)).is_none());
            let held = after.get(&value_row_key(&CAP, &place)).unwrap();
            let stored: ValueRow = held.read().unwrap();
            prop_assert_eq!(stored.value, RowValue::Set(Value::Int(cap)));
            prop_assert_eq!(stored.standing, SlotStanding::Settled);
        }
    }
}
