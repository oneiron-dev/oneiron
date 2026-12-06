//! Tests of the third pass: Memory's moves for an arriving mark and the confirmation after the
//! sweep (memory-20), one power for holding, the jobs that may be taken again, the two names of
//! an erase's progress, what each residence level is sent from a machine's own word, the
//! protected tables, the cut of a removed machine by the log's ancestry, the switch of
//! replica-19, and the archive's fullness, files and secrets.

use core_schedule::JobDeclRules;
use crate::behind::{Level, PeerWants, exchanged, move_copy, units_for_peer};
use crate::copies::{
    BringIn, CarriedSecret, Fullness, ImageForm, KeyCustody, NoOpenForms, RestoreFacts, TakeOut, attached_files, bring_in, export_fullness,
    restore_over_live, restore_over_live_under, seal_image, take_out, verify_archive,
};
use crate::holding::{Carriage, Follows, carry_erase, carry_progress, confirmations, follows_of, holder_facts, machine_writer, say_follows, say_opened, who_else_holds};
use crate::life::{BehindMove, BehindState};
use crate::merge::mark_delete;
use crate::receive::{Handed, Outcome, RemovalCut, receive, receive_with_cuts};
use crate::tests::*;
use crate::unit::{CarriedRow, Unit, mark_key_in};
use crate::{DELETED_SINCE_THE_COPY, DeletedSinceTheCopy, POWER_CARRY, POWER_HOLD, PROTECTED_TABLES, RESIDENCE_LEVELS, TABLE_DELETE_MARK, notion, protected_tables, words};
use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
use core_decls::grant::Holder;
use core_grant::{Giver, Grant, GrantId, GrantKind, GrantState, Narrowing, Reach};
use core_machine::MachineId;
use core_memory::shapes::KIND_EDGE;
use core_rows::memory::{EntityBody, EntityId, NewRecord, Source, WriterClass, record_key};
use core_memory::{DeleteCause, KIND_CONTACT, Mark, NewEdge, PresenceState, carry_step, delete, edge_key, entity_key, erase_begin, mark_key_of, mark_of, presence, purge, put_edge, put_entity, put_record};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::{KIND_CUSTODY_RECORD, PutAsk, PutBy, SecretValue, TABLE_CUSTODY};
use core_secret::{FileKey, Keystore};
use core_rows::store::{Batch, BlobHash, Change, Draft, KindDecl, Op, RowKey, Stamp, View};
use core_store::Store;
use core_vault::log::log_place;
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn kinds_of(c: &Copy) -> Vec<KindDecl> {
    c.kinds.iter().map(|d| d.what.clone()).collect()
}

pub(crate) fn memory_kind(name: Name) -> KindDecl {
    core_memory::kinds().into_iter().find(|k| k.name == name).expect("Memory declares the kind")
}

fn record_at(c: &Copy, at: u64, origin: &str, place: Place) -> (RowKey, Batch) {
    let new = NewRecord {
        place,
        text: format!("the words of {origin}"),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    };
    let (rid, batch) = put_record(&c.view(), &memo_kind(), &c.cx(at), new).expect("the record is put");
    (record_key(rid), batch)
}

pub(crate) fn entity_at(c: &mut Copy, at: u64, name: &str, place: Place) -> (EntityId, RowKey) {
    let e = EntityId::of(&[b"an origin outside the content", name.as_bytes()]);
    let batch = put_entity(&c.view(), &memory_kind(KIND_CONTACT), &c.cx(at), e, place, &EntityBody::new(KIND_CONTACT, name), &[]).expect("the entity");
    c.write(at, batch);
    (e, entity_key(e))
}

/// A batch committed on `c` as written by another machine (its word, arrived).
pub(crate) fn write_as(c: &mut Copy, machine: MachineId, at: u64, batch: Batch) {
    let stamp = Stamp { who: machine.0, when: Moment(at), basis: id("act"), machine: machine.0 };
    c.handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}

/// The Gate's `receive` for one unit with RP-13's cuts given in either form.
fn take_cut(c: &mut Copy, v: &Vault, from: MachineId, unit: &Unit, cuts: &BTreeMap<MachineId, RemovalCut>) -> Result<Outcome, Refusal> {
    let view = c.view();
    let h = Handed {
        this: c.me,
        from,
        machines: &v.machines,
        this_carries: &v.carries[&c.me],
        sender_carries: &v.carries[&from],
        kinds: &c.kinds,
        under_hold: &v.under_hold,
        protected: &v.protected,
        removed_through: &v.removed_through,
        pins: &v.pins,
        proves: crate::tests::proved_by_its_digest,
        catalogue_table: None,
        at: Moment(900),
    };
    receive_with_cuts(&view, unit, &h, cuts).map(|t| t.outcome)
}

/// A erases `key`: the first commit, the purge, and the units that carry it on.
fn erase_on(a: &mut Copy, v: &Vault, key: &RowKey, at: u64) -> Vec<Unit> {
    let (_, first) = erase_begin(&a.view(), &a.cx(at), key).expect("the erase begins");
    a.write(at, first);
    let second = purge(&a.view(), &a.cx(at + 1), key).expect("the purge");
    a.write(at + 1, second);
    let marker = a.store.markers(&core_memory::words::WORK_ERASE_CARRY).into_iter().next().expect("the carry is owed");
    let who = who_else_holds(&a.view(), a.me, &v.machines, &world("w1"), &BTreeSet::new(), 0);
    let (units, batch) = carry_erase(&a.view(), &marker.key, &who, a.me, Moment(at + 2)).expect("carried on");
    a.write(at + 2, batch);
    units
}

fn row_keys(units: &[Unit]) -> BTreeSet<RowKey> {
    units
        .iter()
        .filter_map(|u| match u {
            Unit::Row(r) if r.row.place != log_place() && !r.key.table.is_under(&Name::new("memory.index")) => Some(r.key.clone()),
            _ => None,
        })
        .collect()
}

fn wants(machine: MachineId, level: Level) -> PeerWants {
    PeerWants { machine, level, carriage: Carriage::whole_vault(), follows: BTreeSet::new(), since: None, predicted: BTreeSet::new() }
}

// ---------------------------------------------------------------------------------------------
// 1. Memory's moves: an arriving erase, and the confirmation after the sweep (memory-20)
// ---------------------------------------------------------------------------------------------

#[test]
fn memory_20_a_machine_that_held_the_bytes_confirms_after_its_sweep_and_one_that_held_none_at_once() {
    let v = Vault::of(&["a", "b", "c"]);
    let mut a = Copy::new("a", true, true);
    let (r, batch) = memo(&a, 10, "r1", "to be erased");
    a.write(10, batch);
    let mut b = Copy::new("b", true, true);
    let units = units_for_peer(&a.view(), &v.machines, &v.full(b.me), None);
    b.take_all(&v, a.me, &units);
    let mut c = Copy::new("c", true, true);
    let erase = erase_on(&mut a, &v, &r, 30);

    // B held the row: Memory's batch owes its sweep, and B confirms only after it.
    b.take_all(&v, a.me, &erase);
    assert!(b.view().get(&r).is_none());
    assert!(confirmations(&b.view(), &r).is_empty(), "not in the arriving commit");
    assert_eq!(b.sweep_arrived(40), 1, "after the sweep");
    assert!(confirmations(&b.view(), &r).contains(&b.me));
    assert!(b.store.markers(&core_memory::words::WORK_ERASE_SWEEP_ARRIVED).is_empty(), "the marker is cleared");

    // C never held it: nothing to sweep, so it confirms in the arriving commit.
    c.take_all(&v, a.me, &erase);
    assert!(c.store.markers(&core_memory::words::WORK_ERASE_SWEEP_ARRIVED).is_empty());
    assert!(confirmations(&c.view(), &r).contains(&c.me));
    assert!(matches!(mark_of(&c.view(), &r), Some(Mark::Erased { .. })), "the mark keeps it out on C too");

    // What Memory's `carry_step` needs, from Replica's record, and the writer of a machine's fold.
    let facts = holder_facts(&a.view(), &r, &BTreeSet::new()).expect("A carries the erase");
    assert_eq!(facts.held_by, BTreeSet::from([a.me.0, b.me.0, c.me.0]));
    assert!(facts.confirmed.is_empty(), "nothing has come back to A yet");
    let cx = machine_writer(a.me, Moment(50));
    assert_eq!(cx.writer.class, WriterClass::Machine);
    let marker = a.store.markers(&core_memory::words::WORK_ERASE_CARRY).into_iter().next().expect("the carry marker stays");
    let step = carry_step(&a.view(), &cx, &marker, &facts).expect("Memory's step");
    assert!(!step.done, "unknown is never complete (ME-6)");
}

// ---------------------------------------------------------------------------------------------
// 2. One power for holding a place (gate-j3-1, gate-g7r-8)
// ---------------------------------------------------------------------------------------------

fn grant_row(c: &mut Copy, n: &str, holder: MachineId, power: Name, reach: Reach, narrowings: Vec<Narrowing>) {
    let grant = Grant {
        id: GrantId(id(n)),
        holder: Holder::machine(holder.0),
        role: None,
        powers: BTreeSet::from([power]),
        reach,
        giver: Giver::Root,
        parent: None,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        narrowings,
    };
    let key = RowKey::by_id(TABLE_GRANT, id(n));
    c.write(5, Batch::new().put(Draft::of(key, KIND_GRANT, log_place(), &GrantRow::Vault { grant, state: GrantState::Standing })));
}

#[test]
fn carriage_reads_machine_hold_and_replica_carry_is_no_longer_read() {
    let mut a = Copy::new("a", true, true);
    let (paired, old, narrowed) = (mid("paired"), mid("old"), mid("narrowed"));
    grant_row(&mut a, "g1", paired, POWER_HOLD, Reach::Vault, Vec::new());
    grant_row(&mut a, "g2", old, POWER_CARRY, Reach::Vault, Vec::new());
    let away = Narrowing { at: Reach::At(world("w2")), removes: BTreeSet::from([POWER_HOLD]) };
    grant_row(&mut a, "g3", narrowed, POWER_HOLD, Reach::Vault, vec![away]);
    let (part, unreadable) = part_from_rows(&a.view());
    assert!(unreadable.is_empty());
    assert_eq!(POWER_HOLD, core_machine::powers::HOLD, "the power pairing gives");
    assert!(Carriage::of(&part, paired).is_whole_vault());
    assert!(Carriage::of(&part, old).is_nothing(), "a Grant of `replica.carry` carries nothing now");
    let n = Carriage::of(&part, narrowed);
    assert!(n.admits(&world("w1")) && !n.admits(&world("w2")), "a narrowing that takes the power away is an exception, not the whole Grant");
    assert!(!n.is_whole_vault());
}

// ---------------------------------------------------------------------------------------------
// 3 and 4. The jobs may be taken again; one name for each progress
// ---------------------------------------------------------------------------------------------

#[test]
fn replicas_jobs_are_declared_may_be_taken_again_and_keep_the_schedules_rules() {
    let jobs = notion::jobs();
    assert!(!jobs.is_empty());
    for j in &jobs {
        assert!(j.may_be_taken_again, "{} may be taken again (gate-j2-1)", j.name);
        assert!(j.check().is_ok(), "{}", j.name);
    }
    assert_eq!(crate::path::retry_exchange_job(), jobs[0], "the job armed is the job declared");
}

#[test]
#[allow(deprecated)]
fn carry_progress_is_the_name_and_erase_progress_is_its_alias() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let (r, batch) = memo(&a, 10, "r1", "to be erased");
    a.write(10, batch);
    let _ = erase_on(&mut a, &v, &r, 20);
    let here = carry_progress(&a.view(), &r).expect("A carries the erase");
    assert_eq!(crate::erase_progress(&a.view(), &r), Some(here.clone()));
    assert_eq!(here.holders, BTreeSet::from([a.me, mid("b")]));
    // Memory's report of the same erase is another thing: its stage on this machine.
    let stage = core_memory::erase_progress(&a.view(), &r).expect("Memory's report");
    assert_eq!(stage.stage, PresenceState::ErasedSweepOwed);
}

// ---------------------------------------------------------------------------------------------
// 5a. What a machine follows: its own word, and each residence level sent what the page says
// ---------------------------------------------------------------------------------------------

#[test]
fn each_of_the_six_residence_levels_is_sent_what_the_page_says_it_holds() {
    let v = Vault::of(&["a", "b"]);
    let b = mid("b");
    let mut a = Copy::new("a", true, true);
    let (w1, w2) = (world("w1"), world("w2"));
    // The structure: a row of a core notion's table (Scope's rooms), old.
    let room = RowKey::new(core_scope::TABLE_ROOM, b"room-1".to_vec());
    a.write(10, Batch::new().put(Draft::of(room.clone(), Name::new("scope.room"), w1, &"a room".to_string())));
    // Old content: an entity of w2, an entity of w1 the peer opened with an edge to the first, a
    // record and a pack's note in w2.
    let (e2_id, e2) = entity_at(&mut a, 11, "e2", w2);
    let (e3_id, e3) = entity_at(&mut a, 12, "e3", w1);
    let edge = NewEdge { from: e3_id, to: e2_id, relation: Name::new("knows"), weight: 1.0, place: w1, level: 0, written_from: Vec::new() };
    let batch = put_edge(&a.view(), &memory_kind(KIND_EDGE), &a.cx(13), edge).expect("the edge");
    a.write(13, batch);
    let e3_e2 = edge_key(e3_id, e2_id, &Name::new("knows"));
    let (r2, batch) = record_at(&a, 14, "r2", w2);
    a.write(14, batch);
    let n2 = note_key("n2");
    a.write(15, Batch::new().put(Draft::of(n2.clone(), NOTE, w2, &"old note".to_string())));
    // New content, in the peer's window (from 100): an entity, a record and a note of w1.
    let (_, e1) = entity_at(&mut a, 110, "e1", w1);
    let (r1, batch) = record_at(&a, 120, "r1", w1);
    a.write(120, batch);
    let n1 = note_key("n1");
    a.write(130, Batch::new().put(Draft::of(n1.clone(), NOTE, w1, &"new note".to_string())));

    // B's own word, arrived on A: it follows w2, its window starts at 100, it opened e3.
    let said = Follows { machine: b, worlds: BTreeSet::from([w2.world]), since: Some(Moment(100)), opened: BTreeSet::from([e3.clone()]), at: Moment(140) };
    let batch = say_follows(&a.view(), b, &Carriage::whole_vault(), &said).expect("B says what it follows");
    write_as(&mut a, b, 140, batch);
    assert_eq!(follows_of(&a.view(), b), Some(said));

    let set = |keys: &[&RowKey]| keys.iter().map(|k| (*k).clone()).collect::<BTreeSet<RowKey>>();
    let base = [&room, &e1, &e3, &e3_e2];
    let expected: BTreeMap<Level, BTreeSet<RowKey>> = BTreeMap::from([
        (Level::Thin, BTreeSet::new()),
        (Level::Shallow, set(&base)),
        (Level::FollowWorlds, set(&[&room, &e1, &e3, &e3_e2, &e2, &r2, &n2])),
        (Level::RecentMonths, set(&[&room, &e1, &e3, &e3_e2, &r1, &n1])),
        (Level::Predicted, set(&[&room, &e1, &e3, &e3_e2, &r2])),
        (Level::FullCopy, set(&[&room, &e1, &e2, &e3, &e3_e2, &r1, &r2, &n1, &n2])),
    ]);
    assert_eq!(RESIDENCE_LEVELS.len(), 6);
    for row in RESIDENCE_LEVELS {
        let mut w = wants(b, row.level);
        if row.level == Level::Predicted {
            // The home's walk is handed in (`crate::predict`); here it predicted r2.
            w.predicted = BTreeSet::from([r2.clone()]);
        }
        let sent = units_for_peer(&a.view(), &v.machines, &w, None);
        assert_eq!(row_keys(&sent), expected[&row.level], "level {} \"{}\": {}", row.number, row.name, row.sent);
        assert_eq!(row.level == Level::Thin, sent.is_empty(), "a thin machine is sent nothing at all");
    }

    // The machine's word chooses only inside its Grant: w2 asked for, w1 admitted.
    let mut w = wants(b, Level::FollowWorlds);
    w.carriage = Carriage::at(&[w1]);
    let sent = row_keys(&units_for_peer(&a.view(), &v.machines, &w, None));
    assert!(sent.iter().all(|k| ![&e2, &r2, &n2].contains(&k)), "no row of w2 reaches a machine whose Grant admits w1 only");
}

#[test]
fn a_machine_says_only_what_it_follows_itself_and_only_inside_its_grant() {
    let v = Vault::of(&["a", "b", "c"]);
    let (b, c) = (mid("b"), mid("c"));
    let mut a = Copy::new("a", true, true);
    let said = Follows { machine: b, worlds: BTreeSet::from([id("w2")]), since: None, opened: BTreeSet::new(), at: Moment(1) };
    assert_eq!(say_follows(&a.view(), c, &Carriage::whole_vault(), &said).unwrap_err().word, words::NOT_OWN_FOLLOWS);
    assert_eq!(say_follows(&a.view(), b, &Carriage::at(&[world("w1")]), &said).unwrap_err().word, words::NOT_CARRIED_HERE);
    let batch = say_opened(&a.view(), b, &Carriage::whole_vault(), &[note_key("n1")], Moment(2)).expect("an opened row is added");
    write_as(&mut a, b, 2, batch);
    assert_eq!(follows_of(&a.view(), b).map(|f| f.opened), Some(BTreeSet::from([note_key("n1")])));

    // On arrival: B's row stands when B wrote it; C cannot write B's word, even relayed by B.
    let row = a.view().get(&RowKey::by_id(crate::TABLE_FOLLOWS, b.0)).expect("B's row");
    let unit = |row: core_rows::store::Row| Unit::Row(CarriedRow::new(RowKey::by_id(crate::TABLE_FOLLOWS, b.0), row, crate::MergeRule::LaterStamp, Vec::new()));
    let mut d = Copy::new("d", true, true);
    let mut vd = Vault::of(&["a", "b", "c", "d"]);
    vd.carries = v.carries.clone();
    vd.carries.insert(mid("d"), Carriage::whole_vault());
    assert_eq!(d.take(&vd, b, &unit(row.clone())).expect("B's own word").0, Outcome::Applied);
    let mut forged = row;
    forged.stamp.machine = c.0;
    let mut e = Copy::new("e", true, true);
    let mut ve = Vault::of(&["a", "b", "c", "e"]);
    ve.carries.insert(mid("e"), Carriage::whole_vault());
    assert_eq!(e.take(&ve, b, &unit(forged)).unwrap_err().word, words::NOT_OWN_FOLLOWS);
}

// ---------------------------------------------------------------------------------------------
// 5b. The protected tables; 5c. the cut of a removed machine by the log's ancestry
// ---------------------------------------------------------------------------------------------

#[test]
fn the_protected_tables_are_the_log_the_receipts_and_a_projects_revisions_each_with_its_reason() {
    let names: BTreeSet<Name> = protected_tables().into_iter().collect();
    assert_eq!(names, BTreeSet::from([core_vault::log::TABLE_ACT, Name::new("gate.receipt"), Name::new("project.revision")]));
    assert!(PROTECTED_TABLES.iter().all(|p| !p.why.is_empty()));
    let mut v = Vault::of(&["a", "b"]);
    v.protected = protected_tables();
    let mut b = Copy::new("b", true, true);
    let revision = RowKey::new(Name::new("project.revision"), b"rev-1".to_vec());
    b.write(1, Batch::new().put(Draft::of(revision.clone(), Name::new("project.revision"), world("w1"), &1u8)));
    let mark = delete_mark_unit("a", 20, &revision, world("w1"));
    assert_eq!(b.take(&v, mid("a"), &mark).unwrap().0, Outcome::KeptAsEvidence);
    assert!(b.view().get(&revision).is_some(), "the revision stays (PJ-7)");
}

#[test]
fn rp_13_the_cut_of_a_removed_machine_by_the_log_s_ancestry_and_by_a_moment() {
    let mut v = Vault::of(&["a", "b", "x"]);
    v.machines.remove(&mid("x"));
    let mut a = Copy::new("a", true, true);
    // B relays a row X wrote at 50, resting on the act `act` (its basis).
    let unit = note_unit("x", 50, "nx", "written by x");
    let seen = |bases: &[&str]| BTreeMap::from([(mid("x"), RemovalCut::Seen(bases.iter().map(|b| id(b)).collect()))]);
    let moment = |m: u64| BTreeMap::from([(mid("x"), RemovalCut::Moment(Moment(m)))]);
    let refused = |r: Result<Outcome, Refusal>| r.unwrap_err().word;
    assert_eq!(refused(take_cut(&mut a, &v, mid("b"), &unit, &seen(&["other"]))), words::WRITTEN_AFTER_REMOVAL, "the remover never saw its basis");
    assert_eq!(refused(take_cut(&mut a, &v, mid("b"), &unit, &seen(&[]))), words::WRITTEN_AFTER_REMOVAL, "no removing act here: believe nothing");
    assert_eq!(refused(take_cut(&mut a, &v, mid("b"), &unit, &moment(40))), words::WRITTEN_AFTER_REMOVAL);
    assert_eq!(take_cut(&mut a, &v, mid("b"), &unit, &moment(60)), Ok(Outcome::Applied));
    assert_eq!(take_cut(&mut a, &v, mid("b"), &unit, &seen(&["act"])), Ok(Outcome::Applied), "its basis lies in the remover's past");
    // `receive` keeps reading the moment of `Handed`, as before.
    v.removed_through.insert(mid("x"), Moment(40));
    let view = a.view();
    let h = Handed {
        this: a.me,
        from: mid("b"),
        machines: &v.machines,
        this_carries: &v.carries[&a.me],
        sender_carries: &v.carries[&mid("b")],
        kinds: &a.kinds,
        under_hold: &v.under_hold,
        protected: &v.protected,
        removed_through: &v.removed_through,
        pins: &v.pins,
        proves: crate::tests::proved_by_its_digest,
        catalogue_table: None,
        at: Moment(900),
    };
    assert_eq!(receive(&view, &unit, &h).unwrap_err().word, words::WRITTEN_AFTER_REMOVAL);
}

// ---------------------------------------------------------------------------------------------
// 6. A restore over a live vault: RP-3 against ME-9, one switch (replica-19)
// ---------------------------------------------------------------------------------------------

/// A vault with a record and a note, an image of it, then both deleted here: the case that divides
/// RP-3 from ME-9.
fn deleted_since_the_image() -> (Copy, crate::copies::SavedImage, FileKey, RowKey) {
    let mut b = Copy::new("b", true, true);
    let (m, batch) = memo(&b, 10, "m1", "a record");
    b.write(10, batch);
    b.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"a note".to_string())));
    let key = FileKey::generate();
    let image = seal_image(&b.view(), ImageForm::Backup, &kinds_of(&b), &key, None, Moment(12)).expect("an image");
    let batch = mark_delete(&b.view(), &note_key("n1"), Moment(20)).expect("deleted");
    b.write(20, batch);
    let batch = delete(&b.view(), &b.cx(21), &m, DeleteCause::Asked).expect("deleted");
    b.write(21, batch);
    (b, image, key, m)
}

fn restore_under(b: &mut Copy, image: &crate::copies::SavedImage, key: &FileKey, reading: DeletedSinceTheCopy) -> u64 {
    let kinds = kinds_of(b);
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(30), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let restored = restore_over_live_under(&b.view(), image, key, &facts, reading).expect("restores");
    let stood_out = restored.report.deleted_since.values().sum();
    let stamp = b.stamp(30);
    b.handle.apply(restored.into_change(&stamp)).expect("applies");
    stood_out
}

#[test]
fn replica_19_under_rp_3_a_row_deleted_since_the_image_stays_deleted_and_its_mark_stays() {
    let (mut b, image, key, m) = deleted_since_the_image();
    assert_eq!(restore_under(&mut b, &image, &key, DeletedSinceTheCopy::StaysDeleted), 2);
    let view = b.view();
    assert!(view.get(&m).is_none() && view.get(&note_key("n1")).is_none());
    assert!(matches!(mark_of(&view, &m), Some(Mark::Deleted { .. })), "the mark is kept for good");
    assert!(view.get(&mark_key_in(TABLE_DELETE_MARK, &note_key("n1"))).is_some());
}

#[test]
fn replica_19_under_me_9_a_row_deleted_since_the_image_comes_back_and_its_mark_is_lifted() {
    let (mut b, image, key, m) = deleted_since_the_image();
    assert_eq!(restore_under(&mut b, &image, &key, DeletedSinceTheCopy::ComesBack), 0);
    let view = b.view();
    assert!(view.get(&m).is_some() && view.get(&note_key("n1")).is_some(), "both come back from the backup");
    assert_eq!(presence(&view, &m), Some(PresenceState::Shown), "and read again");
    assert!(view.get(&mark_key_of(&m)).is_none() && view.get(&mark_key_in(TABLE_DELETE_MARK, &note_key("n1"))).is_none(), "the marks here are lifted");
}

#[test]
fn replica_19_the_restore_over_a_live_vault_follows_the_one_switch() {
    let (b, image, key, _) = deleted_since_the_image();
    let kinds = kinds_of(&b);
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(30), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let public = restore_over_live(&b.view(), &image, &key, &facts).expect("restores");
    let switched = restore_over_live_under(&b.view(), &image, &key, &facts, DELETED_SINCE_THE_COPY).expect("restores");
    assert_eq!(public.report, switched.report);
    assert_eq!(DELETED_SINCE_THE_COPY, DeletedSinceTheCopy::StaysDeleted, "RP-3 is built until the owner rules");
}

// ---------------------------------------------------------------------------------------------
// 7. The archive: may this copy give a whole archive; its files; its secrets
// ---------------------------------------------------------------------------------------------

#[test]
fn whether_this_copy_may_give_a_whole_archive_is_judged_from_replicas_values() {
    let mut v = Vault::of(&["a", "b"]);
    let a = Copy::new("a", true, true);
    let mut b = Copy::new("b", true, true);
    let full = |c: &Copy, v: &Vault, level: Level, carries: &Carriage| export_fullness(&c.view(), &v.machines, c.me, level, carries);
    let whole = Carriage::whole_vault();
    assert!(matches!(full(&a, &v, Level::FullCopy, &whole), Fullness::NotProved(_)), "no home named, another machine in");
    assert_eq!(full(&a, &Vault::of(&["a"]), Level::Shallow, &whole), Fullness::ProvedFull, "the one machine of the vault");
    v.machines.set_home(a.me);
    assert_eq!(full(&a, &v, Level::Shallow, &whole), Fullness::ProvedFull, "only the home keeps everything");
    assert!(matches!(full(&b, &v, Level::Shallow, &whole), Fullness::NotProved(_)), "a shallow machine holds less");
    assert!(matches!(full(&b, &v, Level::FullCopy, &whole), Fullness::NotProved(_)), "not compared with the home");
    // Card T26: "caught up" is no proof; the record of the compare with the home, signed by both, is.
    let fill = move_copy(&b.view(), a.me, BehindMove::Fill, BehindState::Behind, None).expect("filled");
    b.write(1, fill);
    let same = id("digest");
    let caught = exchanged(&b.view(), a.me, same, same, Moment(2)).expect("compared");
    b.write(2, caught);
    assert!(matches!(full(&b, &v, Level::FullCopy, &whole), Fullness::NotProved(_)), "caught up, and no record of the compare");
    let mut ks = Keystore::in_memory();
    let (ka, kb) = (ks.generate(), ks.generate());
    for (m, k) in [(a.me, &ka), (b.me, &kb)] {
        v.machines.admit(core_machine::MachineRecord { key: ks.public(k).expect("held"), ..crate::tests::record(m, 6) });
    }
    let point = crate::copies::point_at_home(&a.view(), &kinds_of(&a), a.me, Moment(3));
    let signed = crate::copies::compare_with_home(&b.view(), &kinds_of(&b), &point, b.me, &ks, &kb).expect("b holds what a held");
    let record = crate::copies::countersign_compare(&point, &signed, &v.machines, &ks, &ka).expect("a signs too");
    b.write(3, crate::copies::keep_compare(&record));
    assert_eq!(full(&b, &v, Level::FullCopy, &whole), Fullness::FullAsOf(record.compared.clone()), "a full copy, full as of its compare with the home");
    assert!(matches!(full(&b, &v, Level::FullCopy, &Carriage::at(&[world("w1")])), Fullness::NotProved(_)), "a Grant that is not the whole vault");
    let (unjoined, _) = Store::open_in_memory();
    assert!(matches!(export_fullness(&unjoined.snapshot(), &v.machines, a.me, Level::FullCopy, &whole), Fullness::NotProved(_)));
}

#[test]
fn an_archive_carries_the_files_handed_in_and_brings_them_back_and_each_secret_with_its_custody_record() {
    let mut src = Copy::new("src", true, true);
    src.write(1, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"with a file".to_string())));
    // A secret of the owner kept in custody, and its row.
    let mut ks = Keystore::in_memory();
    let signer = ks.generate();
    let binding = Binding { account: id("mail"), destination: Destination { host: "mail.example".into(), subdomains: false }, purpose: Name::new("mail.send") };
    let ask = PutAsk { place: world("w1"), bindings: vec![binding], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(2) };
    let kept = core_secret::custody::put(&mut ks, SecretValue::new(b"the value".to_vec()), ask).expect("kept");
    let secret = kept.record.id.0;
    src.write(2, Batch::new().put(Draft::of(RowKey::by_id(TABLE_CUSTODY, secret), KIND_CUSTODY_RECORD, world("w1"), &kept.record)));

    // The files, as the Gate read them from the blob store: one true pair, one false.
    let good = b"the bytes of an attached file".to_vec();
    let files = BTreeMap::from([(BlobHash::of(&good), good.clone()), (BlobHash::of(b"other"), b"not those bytes".to_vec())]);
    let attached = attached_files(&files);
    assert_eq!(attached.iter().filter(|a| a.bytes.is_some()).count(), 1, "a pair whose bytes are not its file is not carried");
    let kinds = kinds_of(&src);
    let out = TakeOut {
        kinds: &kinds,
        open_forms: &NoOpenForms,
        secrets: &[CarriedSecret::new(secret, "the mail key", b"the value".to_vec())],
        secrets_not_opened: &[],
        attached: &attached,
        fullness: Fullness::ProvedFull,
        at: Moment(5),
        by: id("owner"),
    };
    let (archive, _) = take_out(&src.view(), &out, &ks, &signer).expect("the export");
    let maker = verify_archive(&archive).expect("the archive verifies");
    assert!(archive.files().contains_key(&format!("files/{}", BlobHash::of(&good).to_hex())));
    assert!(!archive.files().contains_key(&format!("files/{}", BlobHash::of(b"other").to_hex())));

    // Brought back into an empty place: the file to stage, its use in the change, the secret with
    // the custody record Secret's put needs.
    let mut target = Copy::new("target", true, true);
    let here = kinds_of(&target);
    let owners = BTreeSet::from([maker]);
    let cx = BringIn { kinds: &here, owner_keys: &owners, now: Moment(10), by: id("owner") };
    let brought = bring_in(&target.view(), &archive, &cx).expect("the owner's archive comes in");
    assert_eq!(brought.files_to_stage(), &[(BlobHash::of(&good), good.clone())]);
    assert_eq!(brought.custody.get(&secret).map(|r| r.bindings.clone()), Some(kept.record.bindings.clone()));
    assert_eq!(brought.secrets.len(), 1);
    let change = brought.into_change_with_files(&target.stamp(10));
    assert_eq!(change.ops.iter().filter(|o| matches!(o, Op::UseBlob { .. })).count(), 1);
    for (_, bytes) in brought.files_to_stage() {
        target.handle.stage_blob(bytes).expect("staged");
    }
    target.handle.apply(change).expect("the import lands with its file");
    assert_eq!(target.store.blob(&BlobHash::of(&good)).expect("reads"), Some(good));
    assert!(target.view().get(&note_key("n1")).is_some());
    assert!(target.view().get(&RowKey::by_id(TABLE_CUSTODY, secret)).is_none(), "a custody row never lands from an archive");

    // Someone else's archive brings no file in: its rows are retained.
    let mut other = Copy::new("other", true, true);
    let nobody = BTreeSet::new();
    let cx = BringIn { kinds: &here, owner_keys: &nobody, now: Moment(10), by: id("owner") };
    let theirs = bring_in(&other.view(), &archive, &cx).expect("retained");
    assert!(!theirs.report.own && theirs.files_to_stage().is_empty());
    let change = theirs.into_change_with_files(&other.stamp(10));
    other.handle.apply(change).expect("retained rows land");
}
