//! Tests of the second pass: the halves' lists joined, the one residence table, Memory's asks
//! (one index upkeep per batch, `admit_way_in` for every row, entries made in the arriving
//! commit), the gap of the first proof (rows derived on the receiving machine), the join of a
//! restored copy against the live part, and RP-3 by every way in.

use crate::behind::{Level, eviction, fresh_state_for, move_copy, take_replacement, units_for_peer};
use crate::copies::{
    BringIn, Fullness, ImageForm, KIND_ACT_NO_OTHER_MACHINE_LEFT, KeyCustody, NoOpenForms, NoOtherMachineLeft, RestoreFacts, TakeOut,
    approve_retained, bring_in, copy_state, join_on_owners_word, judge_full_copy, land_into_empty, mark_full_copy, restore_over_live,
    seal_image, take_out,
};
use crate::holding::{Carriage, Holding, carry_erase, confirm_here, confirmations, record_holding, who_else_holds};
use crate::life::{BehindMove, BehindState};
use crate::merge::{DeleteMark, MergeRule, mark_delete};
use crate::notion;
use crate::receive::{relink, set_aside_rows};
use crate::tests::*;
use crate::unit::{CarriedRow, Unit, mark_key_in};
use crate::{RESIDENCE_LEVELS, TABLE_CONFLICT, TABLE_DELETE_MARK};
use core_machine::{MachineClass, MachinePart, MachineRecord, MachineStanding, Residence, ResidenceLevel};
use core_memory::index;
use core_memory::shapes::{KIND_EDGE, KIND_RECORD, TABLE_MARK};
use core_rows::memory::{EntityBody, EntityId, NewRecord, Source, record_key};
use core_memory::{DeleteCause, DocumentChange, KIND_CONTACT, Mark, NewEdge, SealCause, delete, edit_document, erase_begin, lineage_of, mark_key_of, mark_of, purge, put_edge, put_entity, put_record, entity_key};
use core_base::register::{Name, RegisterBuilder};
use core_rows::scope::{Moment, Place};
use core_secret::{FileKey, Keystore};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, View};
use core_store::Snapshot;
use core_vault::{ActBody, SignedAct, VaultId};
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn kinds_of(c: &Copy) -> Vec<KindDecl> {
    c.kinds.iter().map(|d| d.what.clone()).collect()
}

fn record_kind() -> KindDecl {
    core_memory::kinds().into_iter().find(|k| k.name == KIND_RECORD).expect("Memory declares its record")
}

/// A record derived from `from`, written on `c` under `kind`.
fn derived(c: &Copy, at: u64, origin: &str, text: &str, from: &RowKey, kind: &KindDecl) -> (RowKey, Batch) {
    let new = NewRecord {
        place: world("w1"),
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::Inferred,
        level: 0,
        written_from: vec![from.clone()],
        origin: origin.as_bytes().to_vec(),
    };
    let (rid, batch) = put_record(&c.view(), kind, &c.cx(at), new).expect("the derived record is put");
    (record_key(rid), batch)
}

/// A erases `key`: the first commit, the purge, and the units that carry it on.
fn erase_on(a: &mut Copy, v: &Vault, key: &RowKey, at: u64) -> Vec<Unit> {
    let (_, first) = erase_begin(&a.view(), &a.cx(at), key).expect("the erase begins");
    a.write(at, first);
    let second = purge(&a.view(), &a.cx(at + 1), key).expect("the purge");
    a.write(at + 1, second);
    let carry = a.store.markers(&core_memory::words::WORK_ERASE_CARRY);
    let marker = carry.iter().find(|m| m.key == postcard::to_allocvec(key).expect("a key encodes")).expect("the carry is owed");
    let who = who_else_holds(&a.view(), a.me, &v.machines, &world("w1"), &BTreeSet::new(), 0);
    let (units, batch) = carry_erase(&a.view(), &marker.key, &who, a.me, Moment(at + 2)).expect("carried on");
    a.write(at + 2, batch);
    units
}

fn marked_keys(units: &[Unit]) -> BTreeSet<RowKey> {
    units
        .iter()
        .filter_map(|u| match u {
            Unit::EraseMark(m) | Unit::DeleteMark(m) => m.marked(),
            _ => None,
        })
        .collect()
}

fn unit_of<'a>(units: &'a [Unit], key: &RowKey) -> &'a Unit {
    units.iter().find(|u| matches!(u, Unit::Row(r) if &r.key == key)).expect("the row is among the units")
}

fn send(from: &Copy, to: &mut Copy, v: &Vault) {
    let units = units_for_peer(&from.view(), &v.machines, &v.full(to.me), None);
    to.take_all(v, from.me, &units);
}

fn index_rows(c: &Copy, table: &Name) -> usize {
    c.view().scan(table, b"").len()
}

fn has_entries(c: &Copy, key: &RowKey) -> bool {
    c.view().get(&RowKey::new(index::TABLE_ROW, index::encode_row_key(key))).is_some()
}

/// A restored copy: an image of `of`, landed into a new empty store named `name`.
fn landed_from(of: &Copy, name: &str, knows_pack: bool) -> Copy {
    let key = FileKey::generate();
    let kinds = kinds_of(of);
    let image = seal_image(&of.view(), ImageForm::Backup, &kinds, &key, None, Moment(500)).expect("an image");
    let mut x = Copy::new(name, knows_pack, true);
    let custody = KeyCustody::default();
    let here = kinds_of(&x);
    let facts = RestoreFacts { kinds: &here, custody: &custody, now: Moment(600), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let restored = land_into_empty(&x.view(), &image, &key, &facts).expect("the image lands");
    let stamp = x.stamp(600);
    x.handle.apply(restored.into_change(&stamp)).expect("the restore applies");
    x
}

/// The owner's word that no other machine is left, which joins `x`.
fn join_on_word(x: &mut Copy, at: u64) {
    let mut ks = Keystore::in_memory();
    let owner = ks.generate();
    let storage = copy_state(&x.view()).storage;
    let vault = VaultId(id("vault"));
    let payload = postcard::to_allocvec(&NoOtherMachineLeft { storage, vault }).expect("encodes");
    let signer = ks.public(&owner).expect("held");
    let body = ActBody { vault: Some(vault), kind: KIND_ACT_NO_OTHER_MACHINE_LEFT, payload, signer, seq: 1, parents: vec![], at: Moment(at), actor: None };
    let act = SignedAct::sign(body, &ks, &owner).expect("signed");
    let joined = join_on_owners_word(&x.view(), &act, &BTreeSet::from([signer])).expect("joins on the owner's word");
    x.write(at, joined);
}

// ---------------------------------------------------------------------------------------------
// 1. One list of each sort for the crate
// ---------------------------------------------------------------------------------------------

#[test]
fn the_halves_lists_are_joined_and_no_name_is_declared_twice_across_them() {
    let unique = |names: Vec<Name>, what: &str| {
        let set: BTreeSet<&Name> = names.iter().collect();
        assert_eq!(set.len(), names.len(), "a {what} is declared once across both halves");
    };
    let kinds = notion::kinds();
    assert_eq!(kinds.len(), crate::kinds().len() + crate::copies::kinds().len());
    unique(kinds.iter().map(|k| k.name.clone()).collect(), "kind");
    unique(kinds.iter().map(|k| k.table.clone()).collect(), "table");
    unique(notion::words(), "word");
    unique(notion::work(), "marker of owed work");
    unique(notion::ACT_KINDS.to_vec(), "kind of signed act");
    let purposes: Vec<(&str, core_base::fingerprint::Purpose)> = notion::purposes().into_iter().map(|p| ("replica", p)).collect();
    assert!(core_base::fingerprint::check_purposes_distinct(&purposes).is_ok(), "the purposes are distinct across both halves");
    // No word of one half is a marker or a kind of the other.
    let words: BTreeSet<Name> = notion::words().into_iter().collect();
    assert!(notion::work().iter().all(|w| !words.contains(w)));
    assert!(kinds.iter().all(|k| !words.contains(&k.name)));
    // Every name sits under the notion's own name.
    for n in notion::words().iter().chain(notion::work().iter()).chain(kinds.iter().map(|k| &k.name)).chain(notion::ACT_KINDS) {
        assert_eq!(n.first_segment(), "replica", "{n}");
    }
    // The whole list declares, as the Gate does it, beside every notion below.
    let mut b = RegisterBuilder::new("kind");
    for (owner, list) in [("store", core_rows::store::kinds()), ("memory", core_memory::kinds()), ("vault", core_vault::kinds()), ("replica", kinds)] {
        for k in list {
            b.declare(&Name::new(owner), k.name.clone(), k).expect("a kind declared once");
        }
    }
    let _ = b.close();
    assert_eq!(notion::jobs().len(), 1);
}

#[test]
fn rp_1_to_rp_16_are_each_declared_once_and_every_table_keeps_only_them() {
    let ids: Vec<&str> = notion::INVARIANTS.iter().map(|i| i.id).collect();
    let expected: Vec<String> = (1..=16).map(|n| format!("RP-{n}")).collect();
    let mut sorted: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    sorted.sort_by_key(|s| s[3..].parse::<u32>().expect("RP-n"));
    assert_eq!(sorted, expected, "RP-1 to RP-16, each once");
    for id in &expected {
        let in_live = crate::life::INVARIANTS.iter().filter(|i| i.id == id).count();
        let in_copies = crate::copies::life::INVARIANTS.iter().filter(|i| i.id == id).count();
        assert_eq!(in_live + in_copies, 1, "{id} is declared in exactly one half");
        assert!(notion::carried_by(id).is_some());
    }
    assert!(crate::ARRIVAL_LIFE.faults(notion::INVARIANTS).is_empty());
    assert!(crate::BEHIND_LIFE.faults(notion::INVARIANTS).is_empty());
    assert!(crate::copies::COPY_BACK_LIFE.faults(notion::INVARIANTS).is_empty());
    assert!(crate::copies::ARCHIVE_OUT_LIFE.faults(notion::INVARIANTS).is_empty());
    assert!(crate::copies::HOME_LIFE.faults(notion::INVARIANTS).is_empty());
}

// ---------------------------------------------------------------------------------------------
// 5. The residence dial: one table
// ---------------------------------------------------------------------------------------------

#[test]
fn the_residence_levels_are_one_table_read_by_both_halves() {
    let numbers: Vec<u8> = RESIDENCE_LEVELS.iter().map(|r| r.number).collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5, 6]);
    let names: Vec<&str> = RESIDENCE_LEVELS.iter().map(|r| r.name).collect();
    assert_eq!(names, ["thin", "shallow (the default)", "follow worlds", "recent N months", "predicted", "full copy"], "the page's order");
    let homes: Vec<Level> = RESIDENCE_LEVELS.iter().filter(|r| r.may_become_home).map(|r| r.level).collect();
    assert_eq!(homes, [Level::FullCopy], "only a full copy can become home (RP-8)");
    for row in RESIDENCE_LEVELS {
        assert_eq!(Level::of(Residence(row.number)), row.level);
        assert_eq!(row.level.residence(), Residence(row.number));
        // Machine's own enum numbers the dial the same way; only its fixed comment differs.
        assert_eq!(ResidenceLevel::of(Residence(row.number)).map(|l| l as u8), Ok(row.number));
    }
    assert_eq!(Level::of(Residence(0)), Level::Thin);
    assert_eq!(Level::of(Residence(9)), Level::FullCopy);

    // The copies half reads it: a machine whose holding row names a level that may not become the
    // home is refused, even when its signed mark matches what the home holds.
    let mut ks = Keystore::in_memory();
    let kb = ks.generate();
    let mut machines = MachinePart::default();
    let mb = mid("b");
    machines.admit(MachineRecord { id: mb, key: ks.public(&kb).expect("held"), class: MachineClass::Yours, residence: Residence(6), standing: MachineStanding::In });
    let mut a = Copy::new("a", true, true);
    let mut b = Copy::new("b", true, true);
    for (level, expect_ok) in [(2u8, false), (6u8, true)] {
        let holding = Holding { machine: mb, level: Residence(level), carriage: Carriage::whole_vault(), compared_at: Some(Moment(5)) };
        for c in [&mut a, &mut b] {
            let batch = record_holding(&c.view(), &holding);
            c.write(10 + u64::from(level), batch);
        }
        let kinds = kinds_of(&a);
        let mark = mark_full_copy(&b.view(), &kinds, mb, &ks, &kb, Moment(20)).expect("b marks what it holds");
        let judged = judge_full_copy(&a.view(), &kinds, &machines, &mark);
        assert_eq!(judged.is_ok(), expect_ok, "level {level}: {judged:?}");
        if !expect_ok {
            assert_eq!(judged.unwrap_err().word, crate::copies::words::NOT_A_FULL_COPY);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 2. Memory's asks
// ---------------------------------------------------------------------------------------------

#[test]
fn an_eviction_takes_the_shared_counts_back_once_for_all_its_rows() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let mut keys = Vec::new();
    for (origin, text) in [("m1", "first words"), ("m2", "second words")] {
        let (k, batch) = memo(&a, 10, origin, text);
        a.write(10, batch);
        keys.push(k);
    }
    let mut before = Copy::new("b", true, true);
    let mut after = Copy::new("b", true, true);
    send(&a, &mut before, &v);
    send(&a, &mut after, &v);
    // Since Memory's fourth pass there is no shared count row: each row's word document is its count.
    assert_eq!(index_rows(&before, &index::TABLE_COUNT), 0, "no shared count row is written");
    assert_eq!(index_rows(&before, &index::TABLE_DOCUMENT), 2, "both records are counted, each by its own document");

    // Before the second pass: each row's entries were taken out with its own upkeep and the
    // batches joined; each read the count of two and wrote one, so one document stays counted.
    let view = before.view();
    let mut joined = Batch::new();
    for k in &keys {
        let row = view.get(k).expect("held");
        joined = joined.expect(k.clone(), core_rows::store::Expected::Version(row.version())).delete(k.clone());
        joined = joined.and(index::remove_entries(&view, k));
    }
    before.write(20, joined);
    // Before Memory's fourth pass this left a shared count of one behind with no record left (the
    // fault the second pass found). With one count per row nothing can be left behind:
    assert_eq!(index_rows(&before, &index::TABLE_DOCUMENT), 0, "no count is left behind, whichever way the entries are taken out");

    // Now: one upkeep for the batch, and the count goes.
    let evicted = eviction(&after.view(), &keys);
    after.write(20, evicted);
    assert_eq!(index_rows(&after, &index::TABLE_COUNT), 0, "no count is left");
    assert_eq!(index_rows(&after, &index::TABLE_ROW), 0);
    assert!(after.view().scan(&TABLE_MARK, b"").is_empty(), "and no mark is written (RP-7)");
}

#[test]
fn an_arriving_vector_entry_of_a_row_erased_here_is_refused() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let (r, batch) = memo(&a, 10, "r1", "words");
    a.write(10, batch);
    let mut b = Copy::new("b", true, true);
    send(&a, &mut b, &v);
    let units = erase_on(&mut a, &v, &r, 30);
    b.take_all(&v, a.me, &units);
    let key = RowKey::new(index::TABLE_VECTOR, index::encode_row_key(&r));
    let late = Unit::Row(CarriedRow::new(key.clone(), row_by("a", 20, index::TABLE_VECTOR, world("w1"), "a vector"), MergeRule::LaterStamp, Vec::new()));
    assert_eq!(b.take(&v, a.me, &late).unwrap_err().word, core_memory::words::ROW_ERASED, "judged by the mark of the row it was made from");
    assert!(b.view().get(&key).is_none());
}

#[test]
fn an_arriving_document_edit_indexes_its_entity_in_either_order() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let e = EntityId::of(&[b"page one"]);
    let batch = put_entity(&a.view(), &page_kind(), &a.cx(10), e, world("w1"), &EntityBody::new(PAGE, "a page"), &[]).expect("the entity");
    a.write(10, batch);
    let change = DocumentChange { offset: 0, remove: 0, insert: "words only the edit holds".into(), source: Source::UserStated, written_from: vec![] };
    let batch = edit_document(&a.view(), &page_kind(), &a.cx(11), e, change).expect("the edit");
    a.write(11, batch);
    let entries = |c: &Copy| -> Option<index::RowEntries> { c.view().get(&RowKey::new(index::TABLE_ROW, index::encode_row_key(&entity_key(e))))?.read() };
    let on_a = entries(&a).expect("A indexes the page with its document");

    let units = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    let edit = units.iter().find(|u| matches!(u, Unit::Row(r) if r.key.table == core_memory::shapes::TABLE_DOCUMENT)).expect("the edit travels").clone();
    let entity = unit_of(&units, &entity_key(e)).clone();
    // The entity first, then its edit: the edit's words come in with the edit.
    let mut b1 = Copy::new("b", true, true);
    b1.take(&v, a.me, &entity).expect("the entity lands");
    assert_ne!(entries(&b1).map(|l| l.terms), Some(on_a.terms.clone()), "the label alone");
    b1.take(&v, a.me, &edit).expect("the edit lands");
    assert_eq!(entries(&b1).map(|l| l.terms), Some(on_a.terms.clone()), "the edit indexed its entity");
    // The edit first, then the entity.
    let mut b2 = Copy::new("b", true, true);
    b2.take(&v, a.me, &edit).expect("the edit lands");
    b2.take(&v, a.me, &entity).expect("the entity lands");
    assert_eq!(entries(&b2).map(|l| l.terms), Some(on_a.terms));
    assert!(b1.store.markers(&crate::WORK_INDEX_ARRIVAL).is_empty() && b2.store.markers(&crate::WORK_INDEX_ARRIVAL).is_empty());
}

// ---------------------------------------------------------------------------------------------
// 3. The gap of the first proof: rows derived on the receiving machine
// ---------------------------------------------------------------------------------------------

fn the_gap_on_two_stores(b_knows_pack: bool) {
    let v = Vault::of(&["a", "b", "c"]);
    let mut a = Copy::new("a", true, true);
    let (r, batch) = memo(&a, 10, "r1", "the words to be erased");
    a.write(10, batch);
    let mut b = Copy::new("b", b_knows_pack, true);
    let mut c = Copy::new("c", true, true);
    send(&a, &mut b, &v);
    send(&a, &mut c, &v);
    assert_eq!(has_entries(&b, &r), b_knows_pack, "B indexes A's row only when it knows its kind");

    // B derives D from A's row, and sends it to C before the erase: C holds an old copy of it.
    let (d, batch) = derived(&b, 20, "d1", "what B derived", &r, &record_kind());
    b.write(20, batch);
    assert!(has_entries(&b, &d), "B indexes its own derived row");
    send(&b, &mut c, &v);
    // C derives D2 of the pack's kind and sends it to B, which may not know that kind.
    let (d2, batch) = derived(&c, 21, "d2", "what C derived", &r, &memo_kind());
    c.write(21, batch);
    send(&c, &mut b, &v);
    assert!(b.view().get(&d2).is_some() && lineage_of(&b.view(), &d2).is_some());

    // A erases its row. A has never seen D or D2: its units do not name them.
    let units = erase_on(&mut a, &v, &r, 30);
    let named = marked_keys(&units);
    assert!(named.contains(&r) && !named.contains(&d) && !named.contains(&d2), "the sender's reach is the sender's");

    // B takes the asked row's unit: in that one commit the row, D and D2 go, with their lineage
    // and every index entry, and B's confirmation covers them.
    let (_, then) = b.take(&v, a.me, &units[0]).expect("the erase lands on B");
    let view = b.view();
    for k in [&r, &d, &d2] {
        assert!(view.get(k).is_none(), "{k:?} is gone on B");
        assert!(lineage_of(&view, k).is_none(), "and its lineage");
        assert!(!has_entries(&b, k), "and its index entries");
        assert!(matches!(mark_of(&view, k), Some(Mark::Erased { .. })), "and an erase mark keeps it out");
    }
    assert_eq!(index_rows(&b, &index::TABLE_ROW), 0);
    assert_eq!(index_rows(&b, &index::TABLE_COUNT), 0, "no count is left behind");
    assert!(index_rows(&b, &index::TABLE_POSTING) == 0 && index_rows(&b, &index::TABLE_TEXT) == 0);
    // Third pass (memory-20): B held the bytes, so its sweep is owed and it confirms after it.
    assert!(!confirmations(&view, &r).contains(&b.me), "no confirmation in the arriving commit");
    assert_eq!(b.store.markers(&core_memory::words::WORK_ERASE_SWEEP_ARRIVED).len(), 1, "B owes the sweep of its carriers");
    assert!(then.contains(&crate::Then::RetireKeys(d.clone())) && then.contains(&crate::Then::RetireKeys(d2.clone())));
    b.take_all(&v, a.me, &units[1..]);
    assert_eq!(b.sweep_arrived(36), 1);
    assert!(confirmations(&b.view(), &r).contains(&b.me), "B's confirmation, once it swept, covers R, D and D2");

    // An old copy of either, from C (which has not taken the erase), never comes back on B.
    let late = units_for_peer(&c.view(), &v.machines, &v.full(mid("b")), None);
    for k in [&r, &d, &d2] {
        assert_eq!(b.take(&v, c.me, unit_of(&late, k)).unwrap_err().word, core_memory::words::ROW_ERASED, "{k:?} on B");
    }
    // B's marks travel: A keeps D and D2 out too, though it never held them.
    send(&b, &mut a, &v);
    for k in [&r, &d, &d2] {
        assert_eq!(a.take(&v, c.me, unit_of(&late, k)).unwrap_err().word, core_memory::words::ROW_ERASED, "{k:?} on A");
    }
    // And C, once the erase reaches it, takes D and D2 out by its own reach as well.
    c.take_all(&v, a.me, &units);
    assert!(c.view().get(&d).is_none() && c.view().get(&d2).is_none());
}

#[test]
fn the_first_proof_rows_derived_on_the_receiving_machine_go_with_the_erase() {
    the_gap_on_two_stores(true);
}

#[test]
fn the_first_proof_rows_derived_on_the_receiving_machine_go_also_when_it_does_not_know_the_kind() {
    the_gap_on_two_stores(false);
}

#[test]
fn a_delete_that_arrives_takes_the_parts_written_here_and_a_retention_drop_seals_what_was_derived_here() {
    let v = Vault::of(&["a", "b"]);
    let contact = core_memory::kinds().into_iter().find(|k| k.name == KIND_CONTACT).expect("the contact kind");
    let edge = core_memory::kinds().into_iter().find(|k| k.name == KIND_EDGE).expect("the edge kind");
    let mut a = Copy::new("a", true, true);
    let e = EntityId::of(&[b"ann"]);
    let batch = put_entity(&a.view(), &contact, &a.cx(10), e, world("w1"), &EntityBody::new(KIND_CONTACT, "Ann"), &[]).expect("Ann");
    a.write(10, batch);
    let (r2, batch) = memo(&a, 11, "r2", "kept for a while");
    a.write(11, batch);
    let mut b = Copy::new("b", true, true);
    send(&a, &mut b, &v);
    // On B: an edge from Ann (a part of her, written here), and a row derived from A's record.
    let f = EntityId::of(&[b"fay"]);
    let batch = put_entity(&b.view(), &contact, &b.cx(20), f, world("w1"), &EntityBody::new(KIND_CONTACT, "Fay"), &[]).expect("Fay");
    b.write(20, batch);
    let new = NewEdge { from: e, to: f, relation: Name::new("knows"), weight: 1.0, place: world("w1"), level: 0, written_from: Vec::new() };
    let batch = put_edge(&b.view(), &edge, &b.cx(21), new).expect("the edge");
    b.write(21, batch);
    let part = core_memory::parts_of(&b.view(), &entity_key(e)).into_iter().find(|k| k.table == core_memory::shapes::TABLE_EDGE).expect("the edge is a part");
    let (d3, batch) = derived(&b, 22, "d3", "derived from a record that retention drops", &r2, &record_kind());
    b.write(22, batch);

    // A deletes Ann (asked) and drops its record by retention.
    let batch = delete(&a.view(), &a.cx(30), &entity_key(e), DeleteCause::Asked).expect("deleted");
    a.write(30, batch);
    let batch = core_memory::drop_by_retention(&a.view(), &a.cx(31), &r2).expect("dropped");
    a.write(31, batch);
    send(&a, &mut b, &v);

    let view = b.view();
    assert!(view.get(&entity_key(e)).is_none());
    assert!(view.get(&part).is_none(), "the part written here goes with its entity");
    assert!(matches!(mark_of(&view, &part), Some(Mark::Deleted { .. })), "with its own delete mark");
    assert!(view.get(&entity_key(f)).is_some(), "the other end stays");
    assert_eq!(lineage_of(&view, &d3).and_then(|l| l.sealed), Some(SealCause::SourceDropped), "what was derived here is sealed (ME-13)");
    assert!(!has_entries(&b, &d3), "and leaves the index");
}

#[test]
fn a_replacement_takes_out_what_was_derived_here_from_an_erased_row_and_keeps_no_copy_of_it() {
    let mut v = Vault::of(&["a", "b"]);
    v.machines.set_home(mid("a"));
    let mut a = Copy::new("a", true, true);
    let (r, batch) = memo(&a, 10, "r1", "erased while B was away");
    a.write(10, batch);
    let mut b = Copy::new("b", true, true);
    send(&a, &mut b, &v);
    let fill = move_copy(&b.view(), a.me, BehindMove::Fill, BehindState::Behind, None).expect("filled");
    b.write(11, fill);
    let _ = erase_on(&mut a, &v, &r, 30);
    // Away, B derives a row from A's record; it is B's own write, not yet sent.
    let (d, batch) = derived(&b, 50, "d1", "the erased words, derived", &r, &record_kind());
    b.write(50, batch);
    let behind = move_copy(&b.view(), a.me, BehindMove::FallBehindErase, BehindState::BehindErase, None).expect("behind an erase");
    b.write(51, behind);
    let fresh = fresh_state_for(&a.view(), a.me, &v.machines, &v.full(b.me), None).expect("from the home");
    assert!(!marked_keys(&fresh).contains(&d), "the home does not know D");
    let taken = take_replacement(&b.view(), a.me, &Carriage::whole_vault(), &fresh, &BTreeSet::from([d.clone()])).expect("replaced");
    let stamp = b.stamp(60);
    b.handle.apply(taken.into_change(&stamp)).expect("applies");
    let view = b.view();
    assert!(view.get(&r).is_none() && view.get(&d).is_none(), "the erased row and what B derived from it are gone");
    assert!(matches!(mark_of(&view, &d), Some(Mark::Erased { .. })));
    assert!(view.scan(&TABLE_CONFLICT, b"").is_empty(), "an erased row is not kept as a conflict: that would keep its bytes");
    assert_eq!(index_rows(&b, &index::TABLE_ROW), 0);
    assert_eq!(index_rows(&b, &index::TABLE_COUNT), 0);
}

// ---------------------------------------------------------------------------------------------
// 4. The two halves' seams: a copy that has not joined; RP-3 by every way in
// ---------------------------------------------------------------------------------------------

#[test]
fn rp_12_a_restored_copy_that_has_not_joined_sends_nothing_and_confirms_no_erase() {
    let mut v = Vault::of(&["a", "x"]);
    let mut a = Copy::new("a", true, true);
    let (r, batch) = memo(&a, 10, "r1", "words");
    a.write(10, batch);
    a.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"a note".to_string())));
    let mut x = landed_from(&a, "x", true);
    assert!(!copy_state(&x.view()).joined, "restored, not joined");
    assert!(x.view().get(&r).is_some() && x.view().get(&note_key("n1")).is_some());

    // No send leaves it: sync's units, a fresh state, an erase carried on.
    assert!(units_for_peer(&x.view(), &v.machines, &v.full(a.me), None).is_empty());
    v.machines.set_home(x.me);
    assert_eq!(fresh_state_for(&x.view(), x.me, &v.machines, &v.full(a.me), None).unwrap_err().word, crate::copies::words::WAITS_FOR_JOIN);
    let who = who_else_holds(&x.view(), x.me, &v.machines, &world("w1"), &BTreeSet::new(), 0);
    let marker = postcard::to_allocvec(&r).expect("a key encodes");
    assert_eq!(carry_erase(&x.view(), &marker, &who, x.me, Moment(700)).unwrap_err().word, crate::copies::words::WAITS_FOR_JOIN);

    // It takes an erase in (the join's own work) and does not confirm it.
    let units = erase_on(&mut a, &v, &r, 30);
    x.take_all(&v, a.me, &units);
    assert!(x.view().get(&r).is_none(), "the bytes go");
    assert!(matches!(mark_of(&x.view(), &r), Some(Mark::Erased { .. })), "the mark stays");
    assert!(confirmations(&x.view(), &r).is_empty(), "no confirmation from a copy that has not joined");
    assert!(confirm_here(&x.view(), &r, x.me, Moment(701)).is_empty());

    // Once joined, it sends and confirms.
    join_on_word(&mut x, 800);
    assert!(copy_state(&x.view()).joined);
    assert!(!units_for_peer(&x.view(), &v.machines, &v.full(a.me), None).is_empty());
    assert!(!confirm_here(&x.view(), &r, x.me, Moment(801)).is_empty());
}

#[test]
fn rp_3_a_delete_here_outranks_a_replacement() {
    let mut v = Vault::of(&["a", "b"]);
    v.machines.set_home(mid("a"));
    let mut a = Copy::new("a", true, true);
    let (m, batch) = memo(&a, 10, "m1", "a record");
    a.write(10, batch);
    a.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"a note".to_string())));
    let mut b = Copy::new("b", true, true);
    send(&a, &mut b, &v);
    let fill = move_copy(&b.view(), a.me, BehindMove::Fill, BehindState::Behind, None).expect("filled");
    b.write(12, fill);
    // B deletes both, by Replica's move and by Memory's; the home never heard of it.
    let batch = mark_delete(&b.view(), &note_key("n1"), Moment(20)).expect("deleted");
    b.write(20, batch);
    let batch = delete(&b.view(), &b.cx(21), &m, DeleteCause::Asked).expect("deleted");
    b.write(21, batch);
    let behind = move_copy(&b.view(), a.me, BehindMove::FallBehindErase, BehindState::BehindErase, None).expect("behind");
    b.write(22, behind);
    let mut fresh = fresh_state_for(&a.view(), a.me, &v.machines, &v.full(b.me), None).expect("from the home");
    // The fresh state also carries a weaker mark of the record (a redaction).
    let mut redaction = row_by("a", 90, core_memory::shapes::KIND_REDACTION_MARK, Place::whole_world(world("w1").world), "");
    redaction.body = postcard::to_allocvec(&Mark::Redacted { at: Moment(90) }).expect("a mark encodes");
    fresh.push(Unit::Row(CarriedRow::new(mark_key_of(&m), redaction, MergeRule::StrongerMark, Vec::new())));
    let taken = take_replacement(&b.view(), a.me, &Carriage::whole_vault(), &fresh, &BTreeSet::new()).expect("replaced");
    let stamp = b.stamp(30);
    b.handle.apply(taken.into_change(&stamp)).expect("applies");
    assert!(b.view().get(&note_key("n1")).is_none() && b.view().get(&m).is_none(), "neither comes back");
    assert!(matches!(mark_of(&b.view(), &m), Some(Mark::Deleted { .. })), "the mark keeps its strength");
    assert!(b.view().get(&mark_key_in(TABLE_DELETE_MARK, &note_key("n1"))).is_some());
}

#[test]
fn rp_3_a_delete_here_outranks_an_image_restored_over_the_live_vault_and_the_image_marks_join_by_strength() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, true);
    let (m, batch) = memo(&b, 10, "m1", "a record");
    b.write(10, batch);
    b.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"a note".to_string())));
    let key = FileKey::generate();
    let kinds = kinds_of(&b);
    let image = seal_image(&b.view(), ImageForm::Backup, &kinds, &key, None, Moment(12)).expect("an image");
    let batch = mark_delete(&b.view(), &note_key("n1"), Moment(20)).expect("deleted");
    b.write(20, batch);
    let batch = delete(&b.view(), &b.cx(21), &m, DeleteCause::Asked).expect("deleted");
    b.write(21, batch);
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(30), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let restored = restore_over_live(&b.view(), &image, &key, &facts).expect("restores");
    assert_eq!(restored.report.deleted_since.values().sum::<u64>(), 2, "both stay out: {:?}", restored.report);
    let stamp = b.stamp(30);
    b.handle.apply(restored.into_change(&stamp)).expect("applies");
    assert!(b.view().get(&note_key("n1")).is_none() && b.view().get(&m).is_none(), "the image does not undo a delete here");

    // An image whose mark is stronger than the one here (an older copy landed, a newer image
    // restored over it): the erase of the newer image is joined in and its row leaves.
    let mut s = Copy::new("s", true, true);
    let (r, batch) = memo(&s, 40, "r1", "erased in the newer image");
    s.write(40, batch);
    let older = landed_from(&s, "y", true);
    let units = erase_on(&mut s, &v, &r, 50);
    assert!(!units.is_empty());
    let mut y = older;
    assert!(y.view().get(&r).is_some(), "the older image holds the row");
    let newer = seal_image(&s.view(), ImageForm::Backup, &kinds_of(&s), &key, None, Moment(60)).expect("the newer image");
    let ykinds = kinds_of(&y);
    let facts = RestoreFacts { kinds: &ykinds, custody: &custody, now: Moment(70), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let restored = restore_over_live(&y.view(), &newer, &key, &facts).expect("restores");
    assert!(restored.report.marks_joined >= 1);
    let stamp = y.stamp(70);
    y.handle.apply(restored.into_change(&stamp)).expect("applies");
    assert!(y.view().get(&r).is_none(), "the erase in the image reaches the live row");
    assert!(matches!(mark_of(&y.view(), &r), Some(Mark::Erased { .. })));
}

/// A store whose rows hold a note beside its own delete mark: what a restore under Memory's
/// reading of ME-9 (a deleted row may come back from a backup) leaves behind.
fn a_store_with_a_row_beside_its_delete_mark() -> Copy {
    let mut s = Copy::new("s", true, true);
    s.write(10, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"came back".to_string())));
    s.write(10, Batch::new().put(Draft::of(note_key("n2"), NOTE, world("w1"), &"never deleted".to_string())));
    let mark = crate::draft_in_form(mark_key_in(TABLE_DELETE_MARK, &note_key("n1")), crate::KIND_DELETE_MARK, world("w1"), &DeleteMark { at: Moment(5), by_stamp: false });
    s.write(11, Batch::new().put(mark));
    s
}

#[test]
fn rp_3_a_mark_of_the_copy_itself_keeps_its_row_out_of_an_empty_place_by_an_image_and_by_an_archive() {
    let s = a_store_with_a_row_beside_its_delete_mark();
    let x = landed_from(&s, "x", true);
    assert!(x.view().get(&note_key("n1")).is_none(), "by an image");
    assert!(x.view().get(&note_key("n2")).is_some());
    assert!(x.view().get(&mark_key_in(TABLE_DELETE_MARK, &note_key("n1"))).is_some(), "the mark lands");

    let mut ks = Keystore::in_memory();
    let owner = ks.generate();
    let kinds = kinds_of(&s);
    let out = TakeOut {
        kinds: &kinds,
        open_forms: &NoOpenForms,
        secrets: &[],
        secrets_not_opened: &[],
        attached: &[],
        fullness: Fullness::ProvedFull,
        at: Moment(20),
        by: id("owner"),
    };
    let (archive, _) = take_out(&s.view(), &out, &ks, &owner).expect("the owner's export");
    let mut t = Copy::new("t", true, true);
    let keys = BTreeSet::from([ks.public(&owner).expect("held")]);
    let tkinds = kinds_of(&t);
    let brought = bring_in(&t.view(), &archive, &BringIn { kinds: &tkinds, owner_keys: &keys, now: Moment(30), by: id("owner") }).expect("brought in");
    let stamp = t.stamp(30);
    t.handle.apply(brought.into_change(&stamp)).expect("applies");
    assert!(t.view().get(&note_key("n1")).is_none(), "by an archive");
    assert!(t.view().get(&note_key("n2")).is_some());
    assert_eq!(brought.report.not_landed.get(&NOTE), Some(&1));
}

#[test]
fn rp_3_a_delete_here_outranks_an_approval_of_retained_rows_and_a_relink() {
    let v = Vault::of(&["a", "b", "c"]);
    let mut a = Copy::new("a", true, true);
    let (m, batch) = memo(&a, 10, "m1", "a record");
    a.write(10, batch);
    a.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"a note".to_string())));
    let mut ks = Keystore::in_memory();
    let someone = ks.generate();
    let kinds = kinds_of(&a);
    let out = TakeOut {
        kinds: &kinds,
        open_forms: &NoOpenForms,
        secrets: &[],
        secrets_not_opened: &[],
        attached: &[],
        fullness: Fullness::ProvedFull,
        at: Moment(12),
        by: id("someone"),
    };
    let (archive, _) = take_out(&a.view(), &out, &ks, &someone).expect("an export");

    let mut b = Copy::new("b", true, true);
    send(&a, &mut b, &v);
    let batch = mark_delete(&b.view(), &note_key("n1"), Moment(20)).expect("deleted");
    b.write(20, batch);
    let batch = delete(&b.view(), &b.cx(21), &m, DeleteCause::Asked).expect("deleted");
    b.write(21, batch);
    let bkinds = kinds_of(&b);
    let brought = bring_in(&b.view(), &archive, &BringIn { kinds: &bkinds, owner_keys: &BTreeSet::new(), now: Moment(30), by: id("owner") })
        .expect("someone else's archive is retained");
    b.write(30, brought.batch());
    let approved = approve_retained(&b.view(), brought.report.brought_back, &bkinds).expect("the owner approves");
    b.handle.apply(approved.into_change(&b.stamp(31))).expect("applies");
    assert!(b.view().get(&note_key("n1")).is_none() && b.view().get(&m).is_none(), "an approval does not undo a delete here");

    // A unit set aside, then the row deleted here: a re-link does not bring it back.
    let key = RowKey::new(RECEIPT, b"r1".to_vec());
    let one = Unit::Row(CarriedRow::new(key.clone(), row_by("a", 1, RECEIPT, world("w1"), "one"), MergeRule::ByIdentity, Vec::new()));
    let two = Unit::Row(CarriedRow::new(key.clone(), row_by("c", 2, RECEIPT, world("w1"), "two"), MergeRule::ByIdentity, Vec::new()));
    b.take(&v, a.me, &one).expect("lands");
    b.take(&v, mid("c"), &two).expect("set aside");
    let batch = mark_delete(&b.view(), &key, Moment(40)).expect("deleted");
    b.write(40, batch);
    let (aside, _) = set_aside_rows(&b.view()).remove(0);
    assert_eq!(relink(&b.view(), &aside).unwrap_err().word, core_memory::words::ROW_DELETED);
}

#[test]
fn marks_an_archive_brings_back_keep_their_strength_when_the_live_part_sends_them() {
    let v = Vault::of(&["a", "x", "p"]);
    let mut a = Copy::new("a", true, true);
    let (r, batch) = memo(&a, 10, "r1", "erased before the export");
    a.write(10, batch);
    let mut p = Copy::new("p", true, true);
    send(&a, &mut p, &v);
    // P, an old copy away from the vault, derives a row from it.
    let (d, batch) = derived(&p, 15, "d1", "derived on P", &r, &record_kind());
    p.write(15, batch);
    let _ = erase_on(&mut a, &v, &r, 20);

    let mut ks = Keystore::in_memory();
    let owner = ks.generate();
    let kinds = kinds_of(&a);
    let out = TakeOut {
        kinds: &kinds,
        open_forms: &NoOpenForms,
        secrets: &[],
        secrets_not_opened: &[],
        attached: &[],
        fullness: Fullness::ProvedFull,
        at: Moment(30),
        by: id("owner"),
    };
    let (archive, _) = take_out(&a.view(), &out, &ks, &owner).expect("the owner's export");
    let mut x = Copy::new("x", true, true);
    let keys = BTreeSet::from([ks.public(&owner).expect("held")]);
    let xkinds = kinds_of(&x);
    let brought = bring_in(&x.view(), &archive, &BringIn { kinds: &xkinds, owner_keys: &keys, now: Moment(40), by: id("owner") }).expect("in");
    let stamp = x.stamp(40);
    x.handle.apply(brought.into_change(&stamp)).expect("applies");
    assert!(matches!(mark_of(&x.view(), &r), Some(Mark::Erased { .. })), "the erase mark came back whole");
    assert!(units_for_peer(&x.view(), &v.machines, &v.full(p.me), None).is_empty(), "nothing leaves before the join");
    join_on_word(&mut x, 50);
    send(&x, &mut p, &v);
    assert!(p.view().get(&r).is_none(), "the archive's erase reaches the old copy");
    assert!(matches!(mark_of(&p.view(), &r), Some(Mark::Erased { .. })));
    assert!(p.view().get(&d).is_none(), "with what was derived there");
}

#[test]
fn a_row_brought_back_keeps_its_first_stamp_and_does_not_win_over_a_later_edit() {
    let v = Vault::of(&["a", "x", "p"]);
    let mut a = Copy::new("a", true, true);
    a.write(10, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"the words of the export".to_string())));
    let mut ks = Keystore::in_memory();
    let owner = ks.generate();
    let kinds = kinds_of(&a);
    let out = TakeOut {
        kinds: &kinds,
        open_forms: &NoOpenForms,
        secrets: &[],
        secrets_not_opened: &[],
        attached: &[],
        fullness: Fullness::ProvedFull,
        at: Moment(11),
        by: id("owner"),
    };
    let (archive, _) = take_out(&a.view(), &out, &ks, &owner).expect("the owner's export");
    let mut p = Copy::new("p", true, true);
    send(&a, &mut p, &v);
    p.write(50, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"P's later edit".to_string())));
    let keys = BTreeSet::from([ks.public(&owner).expect("held")]);

    let bring = |name: &str, keep_first: bool| -> Copy {
        let mut x = Copy::new(name, true, true);
        let xkinds = kinds_of(&x);
        let brought = bring_in(&x.view(), &archive, &BringIn { kinds: &xkinds, owner_keys: &keys, now: Moment(10_000), by: id("owner") }).expect("in");
        let stamp = x.stamp(10_000);
        let change = if keep_first { brought.into_change(&stamp) } else { core_rows::store::Change::from_batch(brought.batch(), &stamp) };
        x.handle.apply(change).expect("applies");
        join_on_word(&mut x, 10_001);
        x
    };
    let read = |c: &Copy| c.view().get(&note_key("n1")).and_then(|r| r.read::<String>());

    // With the first stamp: the later edit stands on both, whichever way they exchange.
    let mut x = bring("x", true);
    assert_eq!(x.view().get(&note_key("n1")).map(|r| r.stamp.when), Some(Moment(10)));
    let mut p1 = Copy::new("p", true, true);
    send(&p, &mut p1, &v);
    send(&x, &mut p1, &v);
    assert_eq!(read(&p1).as_deref(), Some("P's later edit"), "the old words do not win");
    send(&p1, &mut x, &v);
    assert_eq!(read(&x).as_deref(), Some("P's later edit"));

    // With the act's stamp, as `batch()` gives: the old words win over the later edit (the trial
    // result of replica-copies-13 at the seam with the live part).
    let x2 = bring("x", false);
    let mut p2 = Copy::new("p", true, true);
    send(&p, &mut p2, &v);
    send(&x2, &mut p2, &v);
    assert_eq!(read(&p2).as_deref(), Some("the words of the export"), "a restamped row overrides the edit");
}

#[test]
fn a_snapshot_of_a_store_with_no_first_commit_counts_as_not_joined() {
    let (store, _) = core_store::Store::open_in_memory();
    let view: Snapshot = store.snapshot();
    assert!(!copy_state(&view).joined);
    let v = Vault::of(&["a", "b"]);
    assert!(units_for_peer(&view, &v.machines, &v.full(mid("b")), None).is_empty(), "it sends nothing");
}
