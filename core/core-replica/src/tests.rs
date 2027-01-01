//! Tests of the live part, on stores in memory, as the Gate would apply what `receive` answers.

use crate::behind::{Level, PeerWants, caught_up, eviction, exchanged, fresh_state_for, holding_digest, move_copy, peer_copy, take_replacement, units_for_peer, StoredBehind};
use crate::holding::{Carriage, HolderAnswer, Holding, LastCopy, carry_erase, confirm_here, carry_progress, next_memory_confirmation, record_holding, who_else_holds};
use crate::merge::{DeleteMark, MergeRule, mark_delete, rule_for};
use crate::receive::{
    Handed, Outcome, SetAsideBody, Then, drop_set_aside, receive, relink, retry_held,
};
use crate::unit::{CarriedRow, CatalogueUnit, MarkUnit, Unit, decode, encode, mark_key_in};
use crate::*;
use core_base::fingerprint::{Id, Purpose};
use core_machine::{MachineClass, MachineId, MachinePart, MachineRecord, MachineStanding, Residence};
use core_memory::index;
use core_rows::memory::TABLE_RECORD;
use core_memory::shapes::TABLE_MARK;
use core_rows::memory::{EntityBody, EntityId, NewRecord, Source, WriteContext, Writer, WriterClass};
use core_memory::{KIND_CONTACT, NewEdge, PresenceState, erase_begin, presence, purge, put_edge, put_entity, put_record, sweep_done};
use core_base::register::{Name, Refusal, Register, RegisterBuilder};
use core_scope::log::History;
use core_scope::thread::PrivateThread;
use core_rows::scope::{Moment, Place, Window};
use core_scope::{Actor, ActorKind, ScopeValue, Sight, TABLE_THREAD};
use core_secret::Keystore;
use core_rows::store::{Batch, Change, Draft, KindDecl, Row, RowKey, Shape, Stamp, View};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const P: Purpose = Purpose::new("test.replica");
pub(crate) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
pub(crate) fn mid(s: &str) -> MachineId {
    MachineId(id(s))
}
pub(crate) fn world(s: &str) -> Place {
    Place::whole_world(id(s))
}
/// Every unit set aside on this machine, in key order.
pub(crate) fn set_aside_rows(view: &dyn View) -> Vec<(RowKey, SetAsideBody)> {
    let read = |(k, r): (Vec<u8>, Row)| {
        Some((RowKey::new(TABLE_SET_ASIDE, k), r.read_in_form::<SetAsideBody>().ok()?))
    };
    view.scan(&TABLE_SET_ASIDE, b"").into_iter().filter_map(read).collect()
}

/// A pack's plain table that travels.
pub(crate) const NOTE: Name = Name::new("notes.note");
/// A pack's table of local authority: it stays on one machine.
pub(crate) const TAG: Name = Name::new("notes.tag");
/// A pack's immutable record in its own table.
pub(crate) const RECEIPT: Name = Name::new("notes.receipt");
/// A pack's kind of Memory's record (in Memory's table), indexed.
pub(crate) const MEMO: Name = Name::new("notes.memo");

pub(crate) fn memo_kind() -> KindDecl {
    let mut k = KindDecl::new(MEMO, TABLE_RECORD, Shape::Record);
    k.indexed.words = true;
    k
}

/// A pack's kind of Memory's entity with a text document, indexed (second pass).
pub(crate) const PAGE: Name = Name::new("notes.page");

pub(crate) fn page_kind() -> KindDecl {
    let mut k = KindDecl::new(PAGE, core_rows::memory::TABLE_ENTITY, Shape::Entity { document: Some(core_rows::store::DocumentForm::Text) });
    k.indexed.words = true;
    k
}

pub(crate) fn pack_kinds() -> Vec<KindDecl> {
    vec![
        KindDecl::new(NOTE, NOTE, Shape::Table),
        KindDecl::new(TAG, TAG, Shape::Table).stays_on_one_machine("a tag is this machine's own"),
        KindDecl::new(RECEIPT, RECEIPT, Shape::Record),
        memo_kind(),
        page_kind(),
    ]
}

/// The table of kinds of one machine. A machine without the pack's body still has its
/// declaration in a full build; `knows_pack: false` is a machine the catalogue has not reached.
pub(crate) fn register(knows_pack: bool, has_index: bool) -> Register<KindDecl> {
    let mut b = RegisterBuilder::new("kind");
    let mut lists = vec![
        ("store", core_rows::store::kinds()),
        // Memory's `kinds()` holds its index kinds since Memory's second pass; a machine that keeps
        // no index knows only the others.
        (
            "memory",
            core_memory::kinds().into_iter().filter(|k| has_index || !k.name.is_under(&Name::new("memory.index"))).collect(),
        ),
        // Second pass: the whole notion's kinds, the copies part's included (a machine's table of
        // kinds holds both halves; the first pass held the live part's only).
        ("replica", crate::notion::kinds()),
        ("vault", core_vault::kinds()),
    ];
    if knows_pack {
        lists.push(("notes", pack_kinds()));
    }
    for (owner, kinds) in lists {
        for k in kinds {
            b.declare(&Name::new(owner), k.name.clone(), k).expect("a kind declared once");
        }
    }
    b.close()
}

/// The catalogue's table, as the Gate hands it (Pack's name for it; Pack sits above Replica).
pub(crate) const CATALOGUE: Name = Name::new("pack.catalogue");

/// The values the Gate would hand down, shared by the machines of one test.
pub(crate) struct Vault {
    pub(crate) machines: MachinePart,
    pub(crate) carries: BTreeMap<MachineId, Carriage>,
    pub(crate) under_hold: BTreeSet<RowKey>,
    pub(crate) protected: Vec<Name>,
    pub(crate) removed_through: BTreeMap<MachineId, Moment>,
    pub(crate) pins: BTreeMap<RowKey, BTreeSet<[u8; 32]>>,
}

pub(crate) fn record(m: MachineId, level: u8) -> MachineRecord {
    let mut ks = Keystore::in_memory();
    let h = ks.generate();
    MachineRecord {
        id: m,
        key: ks.public(&h).expect("the key was made here"),
        class: MachineClass::Yours,
        residence: Residence(level),
        standing: MachineStanding::In,
    }
}

impl Vault {
    pub(crate) fn of(names: &[&str]) -> Vault {
        let mut machines = MachinePart::default();
        let mut carries = BTreeMap::new();
        for n in names {
            machines.admit(record(mid(n), 6));
            carries.insert(mid(n), Carriage::whole_vault());
        }
        Vault {
            machines,
            carries,
            under_hold: BTreeSet::new(),
            protected: Vec::new(),
            removed_through: BTreeMap::new(),
            pins: BTreeMap::new(),
        }
    }
    pub(crate) fn full(&self, m: MachineId) -> PeerWants {
        PeerWants {
            machine: m,
            level: Level::FullCopy,
            carriage: self.carries[&m].clone(),
            follows: BTreeSet::new(),
            places: BTreeSet::new(),
            since: None,
            predicted: BTreeSet::new(),
        }
    }
}

/// One machine's copy: its store, its one write handle, its table of kinds.
pub(crate) struct Copy {
    pub(crate) me: MachineId,
    pub(crate) store: Store,
    pub(crate) handle: WriteHandle,
    pub(crate) kinds: Register<KindDecl>,
    pub(crate) clock: u64,
}

impl Copy {
    pub(crate) fn new(name: &str, knows_pack: bool, has_index: bool) -> Copy {
        let (store, mut handle) = Store::open_in_memory();
        let kinds = register(knows_pack, has_index);
        handle.set_kinds(&kinds).expect("the table of kinds is kept");
        let mut copy = Copy { me: mid(name), store, handle, kinds, clock: 0 };
        // The first commit names this copy: a machine of the vault, so `copy_state` says joined
        // (second pass: a store with no first commit sends nothing and confirms nothing).
        copy.write(0, Batch::new().put(core_rows::store::storage_id_draft(id(&format!("storage of {name}")), world("w1"))));
        copy
    }
    pub(crate) fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    pub(crate) fn stamp(&self, at: u64) -> Stamp {
        Stamp { who: self.me.0, when: Moment(at), basis: id("act"), machine: self.me.0 }
    }
    pub(crate) fn write(&mut self, at: u64, batch: Batch) {
        let stamp = self.stamp(at);
        self.handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
    }
    pub(crate) fn cx(&self, at: u64) -> WriteContext {
        WriteContext { writer: Writer { id: self.me.0, class: WriterClass::Human }, at: Moment(at) }
    }
    /// The Gate's `receive` for one unit, in one commit.
    pub(crate) fn take(&mut self, v: &Vault, from: MachineId, unit: &Unit) -> Result<(Outcome, Vec<Then>), Refusal> {
        self.clock += 1;
        let view = self.store.snapshot();
        let h = Handed {
            this: self.me,
            from,
            machines: &v.machines,
            this_carries: &v.carries[&self.me],
            sender_carries: &v.carries[&from],
            kinds: &self.kinds,
            under_hold: &v.under_hold,
            sweep_owed: crate::receive::sweep_owed_for(unit, |w, k| view.owes_for(w, k)),
            protected: &v.protected,
            removed_through: &v.removed_through,
            pins: &v.pins,
            proves: crate::tests::proved_by_its_digest,
            catalogue_table: Some(&CATALOGUE),
            at: Moment(1_000_000 + self.clock),
        };
        let taken = receive(&view, unit, &h)?;
        let (outcome, then) = (taken.outcome, taken.then.clone());
        let stamp = self.stamp(1_000_000 + self.clock);
        self.handle.apply(taken.into_change(&stamp))?;
        Ok((outcome, then))
    }
    pub(crate) fn take_all(&mut self, v: &Vault, from: MachineId, units: &[Unit]) {
        for u in units {
            let _ = self.take(v, from, u);
        }
    }
    /// The Gate's `tick` over `memory.erase.sweep_arrived` (third pass, memory-20): Memory's
    /// `sweep_step`, the Store compacted when it asks, the marker cleared, and then this machine's
    /// confirmation (`confirm_here`) when the step says so. Gives how many machines confirmed.
    pub(crate) fn sweep_arrived(&mut self, at: u64) -> usize {
        let mut confirmed = 0;
        for m in self.store.markers(&core_memory::words::WORK_ERASE_SWEEP_ARRIVED) {
            let view = self.view();
            let step = core_memory::sweep_step(&view, &machine_writer(self.me, Moment(at)), &m).expect("the sweep's step");
            match step.needs {
                core_memory::Needs::Nothing => {}
                core_memory::Needs::StoreImageThrough(seq) => assert!(self.handle.compact().expect("the store compacts").seq >= seq),
                other => panic!("the sweep waits for {other:?}"),
            }
            let mut change = Change::from_batch(step.batch, &self.stamp(at));
            if step.done {
                change.ops.push(core_rows::store::Op::Clear { work: m.work.clone(), key: m.key.clone(), token: m.token });
            }
            self.handle.apply(change).expect("the sweep lands");
            if step.confirm_here {
                let asked = core_memory::row_of_erase_marker(&m.key).expect("the marker names the asked row");
                let mine = confirm_here(&self.view(), &asked, self.me, Moment(at));
                if !mine.is_empty() {
                    confirmed += 1;
                    self.write(at, mine);
                }
            }
        }
        confirmed
    }
    /// The rows that travel, of any kind, as this machine holds them. Left out: the authority log
    /// (Vault stamps an act on each machine), lineage (sealed may differ, ME-7) and the rows this
    /// machine writes itself on arrival (its confirmations, what it set aside).
    pub(crate) fn travelling(&self) -> BTreeMap<RowKey, Row> {
        let skip = [TABLE_ERASE_CONFIRMATION, TABLE_SET_ASIDE];
        self.view()
            .raw_rows()
            .filter(|(_, r)| self.kinds.get(&r.kind).is_none_or(|d| d.travels()))
            .filter(|(k, _)| !k.table.is_under(&Name::new("vault")) && !skip.contains(&k.table))
            .filter(|(k, _)| k.table != core_memory::shapes::TABLE_LINEAGE)
            .map(|(k, r)| (k.clone(), r.clone()))
            .collect()
    }
}

pub(crate) fn row_by(machine: &str, at: u64, kind: Name, place: Place, body: &str) -> Row {
    Row {
        kind,
        place,
        stamp: Stamp { who: id(machine), when: Moment(at), basis: id("act"), machine: id(machine) },
        body: postcard::to_allocvec(&body.to_string()).unwrap(),
        readers: None,
    }
}

pub(crate) fn note_key(n: &str) -> RowKey {
    RowKey::new(NOTE, n.as_bytes().to_vec())
}

pub(crate) fn note_unit(machine: &str, at: u64, n: &str, body: &str) -> Unit {
    Unit::Row(CarriedRow::new(note_key(n), row_by(machine, at, NOTE, world("w1"), body), MergeRule::LaterStamp, Vec::new()))
}

pub(crate) fn delete_mark_unit(machine: &str, at: u64, key: &RowKey, place: Place) -> Unit {
    let mut mark = row_by(machine, at, KIND_DELETE_MARK, Place::whole_world(place.world), "");
    mark.body = core_rows::form::encode(&DeleteMark { at: Moment(at), by_stamp: false }).unwrap();
    Unit::DeleteMark(MarkUnit::new(mark_key_in(TABLE_DELETE_MARK, key), mark))
}

pub(crate) fn memo(c: &Copy, at: u64, origin: &str, text: &str) -> (RowKey, Batch) {
    let new = NewRecord {
        place: world("w1"),
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, batch) = put_record(&c.view(), &memo_kind(), &c.cx(at), new).expect("the record is put");
    (core_rows::memory::record_key(rid), batch)
}

pub(crate) fn permutations(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    let mut out = Vec::new();
    for p in permutations(n - 1) {
        for i in 0..=p.len() {
            let mut q = p.clone();
            q.insert(i, n - 1);
            out.push(q);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The tables and the declarations
// ---------------------------------------------------------------------------------------------

#[test]
fn the_tables_of_the_live_part_have_no_faults() {
    assert!(ARRIVAL_LIFE.faults(INVARIANTS).is_empty(), "{:?}", ARRIVAL_LIFE.faults(INVARIANTS));
    assert!(BEHIND_LIFE.faults(INVARIANTS).is_empty(), "{:?}", BEHIND_LIFE.faults(INVARIANTS));
    let ids: BTreeSet<_> = INVARIANTS.iter().map(|i| i.id).collect();
    assert_eq!(ids.len(), INVARIANTS.len(), "an invariant is listed once");
    let words = words();
    let unique: BTreeSet<_> = words.iter().collect();
    assert_eq!(unique.len(), words.len(), "a word is declared once");
    assert!(words.iter().chain(work().iter()).all(|w| w.first_segment() == "replica"));
    for k in kinds() {
        assert_eq!(k.name.first_segment(), "replica");
        assert_eq!(k.table.first_segment(), "replica");
    }
    let local: Vec<_> = kinds().into_iter().filter(|k| !k.travels()).map(|k| k.name).collect();
    assert_eq!(local, [KIND_ERASE_CARRY, KIND_SET_ASIDE, KIND_CONFLICT, KIND_PEER], "most of Replica's rows stay on one machine");
    // Every row is declared once beside the other notions' kinds.
    let _ = register(true, true);
}

#[test]
fn a_unit_has_a_versioned_encoding() {
    let u = note_unit("a", 10, "n1", "hello");
    let bytes = encode(&u);
    assert_eq!(bytes[0], crate::unit::UNIT_FORMAT_VERSION);
    assert_eq!(decode(&bytes).unwrap(), u);
    let mut other = bytes.clone();
    other[0] = 2;
    assert_eq!(decode(&other).unwrap_err().word, words::UNIT_FORMAT);
    assert_eq!(decode(&[1, 250, 250]).unwrap_err().word, words::UNIT_UNREADABLE);
    // A row that names readers goes under a number a build from before does not read (it reads 1 to 3), so that build
    // refuses it by the same word as above and never lands the row open (the served floor, run 1).
    use crate::unit::{UNIT_FORMAT_NAMES_ACTOR, UNIT_FORMAT_NAMES_READERS, UNIT_FORMAT_USES_BYTES, UNIT_FORMAT_VERSION};
    assert!(![UNIT_FORMAT_VERSION, UNIT_FORMAT_NAMES_ACTOR, UNIT_FORMAT_USES_BYTES].contains(&UNIT_FORMAT_NAMES_READERS));
    let Unit::Row(c) = u else { unreachable!() };
    let held = Unit::Row(CarriedRow::new(c.key, c.row.with_readers(Some(core_rows::readers::Readers::named([]))), c.merge, c.with));
    assert_eq!(encode(&held)[0], UNIT_FORMAT_NAMES_READERS);
    assert_eq!(decode(&[]).unwrap_err().word, words::UNIT_UNREADABLE);
}

#[test]
fn the_merge_rule_is_one_small_rule_per_shape() {
    let kinds = register(true, true);
    let rule = |kind: &Name, table: &Name| rule_for(kinds.get(kind), table, MergeRule::LaterStamp);
    assert_eq!(rule(&RECEIPT, &RECEIPT), MergeRule::ByIdentity, "an immutable row merges by identity");
    assert_eq!(rule(&core_vault::log::KIND_SIGNED_ACT, &core_vault::log::TABLE_ACT), MergeRule::ByIdentity);
    assert_eq!(rule(&NOTE, &NOTE), MergeRule::LaterStamp, "a row written in place: the later stamp");
    assert_eq!(
        rule(&core_memory::shapes::KIND_CLAIM, &core_rows::memory::TABLE_CLAIM),
        MergeRule::BothStand
    );
    assert_eq!(rule(&MEMO, &TABLE_RECORD), MergeRule::LaterStamp, "Memory's records take a redaction in place");
    assert_eq!(rule(&core_memory::shapes::KIND_ERASE_MARK, &TABLE_MARK), MergeRule::StrongerMark);
    assert_eq!(rule(&KIND_DELETE_MARK, &TABLE_DELETE_MARK), MergeRule::StrongerMark);
    // A kind this machine does not know: the rule the unit carries.
    assert_eq!(rule_for(None, &Name::new("x.y"), MergeRule::ByIdentity), MergeRule::ByIdentity);
}

// ---------------------------------------------------------------------------------------------
// RP-1, RP-5: form and signature, never content or standing
// ---------------------------------------------------------------------------------------------

#[test]
fn rp_1_an_arriving_row_is_checked_for_form_and_not_for_content() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    // Written by someone no Grant knows: the rules for content are not run again on it.
    let u = Unit::Row(CarriedRow::new(note_key("n1"), row_by("nobody", 10, NOTE, world("w1"), "x"), MergeRule::LaterStamp, Vec::new()));
    assert_eq!(b.take(&v, mid("a"), &u).unwrap().0, Outcome::Applied);
    // Bad form: the digest is not the digest of what it carries. Set aside, never applied.
    let Unit::Row(mut bad) = note_unit("a", 11, "n2", "y") else { unreachable!() };
    bad.row.body = postcard::to_allocvec(&"changed in transit".to_string()).unwrap();
    assert_eq!(b.take(&v, mid("a"), &Unit::Row(bad)).unwrap().0, Outcome::SetAside);
    assert!(b.view().get(&note_key("n2")).is_none());
    assert_eq!(set_aside_rows(&b.view())[0].1.why, words::DIGEST_MISMATCH);
    // A row of a known kind in another table is bad form too.
    let wrong = Unit::Row(CarriedRow::new(RowKey::new(RECEIPT, b"r".to_vec()), row_by("a", 12, NOTE, world("w1"), "z"), MergeRule::LaterStamp, Vec::new()));
    assert_eq!(b.take(&v, mid("a"), &wrong).unwrap().0, Outcome::SetAside);
}

/// Property RP14 of brief 16 (the old engine's fixes): work waits until its exact prerequisite is
/// here, and independent work is not blocked by it. An act whose parent has not arrived waits; a
/// row that needs nothing of it lands at once; when the parent arrives, a retry of the waiting act
/// is owed, and it lands.
#[test]
fn rp14_work_waits_for_its_exact_prerequisite_and_independent_work_goes_on() {
    let v = Vault::of(&["a", "b"]);
    let mut ks = Keystore::in_memory();
    let owner = ks.generate();
    let mut chain = core_vault::start::start_a(&ks, &owner, [7; 32], Moment(1)).expect("a vault is rooted");
    let first = chain.first().clone();
    let second = chain.sign_next(&ks, &owner, Name::new("people.test_act"), &1u8, Moment(2)).unwrap().clone();
    let mut b = Copy::new("b", true, false);
    let pin = core_vault::log::pin(&b.view(), chain.vault()).unwrap();
    b.write(1, pin);
    assert_eq!(b.take(&v, mid("a"), &Unit::Act(second.clone())).unwrap().0, Outcome::Waiting);
    assert_eq!(b.take(&v, mid("a"), &note_unit("a", 3, "n1", "independent")).unwrap().0, Outcome::Applied, "not blocked by the waiting act");
    assert!(b.view().get(&note_key("n1")).is_some());
    assert!(b.store.markers(&core_vault::log::WORK_RETRY_HELD).is_empty(), "nothing it waits for has come");
    assert_eq!(b.take(&v, mid("a"), &Unit::Act(first)).unwrap().0, Outcome::Applied);
    assert_eq!(b.store.markers(&core_vault::log::WORK_RETRY_HELD).len(), 1, "its exact prerequisite came: a retry is owed");
    let taken = retry_held(&b.view(), &second.id()).unwrap();
    assert_eq!(taken.then, vec![Then::Fold(second.id())]);
}

// ---------------------------------------------------------------------------------------------
// RP-2: any order, twice, the same rows and the same marks
// ---------------------------------------------------------------------------------------------

pub(crate) fn thread_units() -> (Unit, Unit) {
    let starter = Actor { who: id("ana"), kind: ActorKind::Human };
    let start = PrivateThread::start(id("t1"), id("room"), world("w1"), &starter, Moment(1)).unwrap().roster;
    let on_a = start.add(&starter, id("bo"), History::Full, Moment(5)).unwrap().roster;
    let on_c = start.add(&starter, id("cy"), History::FromNow, Moment(6)).unwrap().roster;
    let key = RowKey::by_id(TABLE_THREAD, id("t1"));
    let row = |m: &str, at: u64, t: &PrivateThread| Row {
        body: t.to_bytes(),
        ..row_by(m, at, Name::new("scope.thread_audience"), world("w1"), "")
    };
    (
        Unit::Row(CarriedRow::new(key.clone(), row("a", 5, &on_a), MergeRule::LaterStamp, Vec::new())),
        Unit::Row(CarriedRow::new(key, row("c", 6, &on_c), MergeRule::LaterStamp, Vec::new())),
    )
}

// ---------------------------------------------------------------------------------------------
// RP-3: a delete outranks any later change; a protected row keeps its row
// ---------------------------------------------------------------------------------------------

#[test]
fn rp_3_a_hard_delete_outranks_any_later_change_that_arrives() {
    let v = Vault::of(&["a", "b", "c"]);
    let mark = delete_mark_unit("a", 20, &note_key("n1"), world("w1"));
    let later_change = note_unit("a", 99, "n1", "written later elsewhere");
    // The mark first, then a change stamped later: refused.
    let mut b = Copy::new("b", true, false);
    assert_eq!(b.take(&v, mid("a"), &mark).unwrap().0, Outcome::Applied);
    assert_eq!(b.take(&v, mid("a"), &later_change).unwrap_err().word, core_memory::words::ROW_DELETED);
    // The change first, then the mark: the row goes, the mark stays.
    let mut c = Copy::new("c", true, false);
    c.take(&v, mid("a"), &later_change).unwrap();
    c.take(&v, mid("a"), &mark).unwrap();
    assert!(c.view().get(&note_key("n1")).is_none());
    assert_eq!(b.travelling(), c.travelling());
    // The local move writes the mark with the delete.
    let mut a = Copy::new("a", true, true);
    a.write(1, Batch::new().put(Draft::of(note_key("n9"), NOTE, world("w1"), &"x".to_string())));
    let batch = mark_delete(&a.view(), &note_key("n9"), Moment(2)).unwrap();
    a.write(2, batch);
    assert!(a.view().get(&mark_key_in(TABLE_DELETE_MARK, &note_key("n9"))).is_some());
    assert!(mark_delete(&a.view(), &RowKey::new(TABLE_RECORD, b"r".to_vec()), Moment(3)).is_err(), "Memory deletes its own rows");
}

#[test]
fn rp_3_a_delete_mark_for_a_row_the_engine_protects_is_kept_as_evidence() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let act_key = RowKey::new(core_vault::log::TABLE_ACT, b"some-act".to_vec());
    b.write(1, Batch::new().put(Draft::of(act_key.clone(), core_vault::log::KIND_SIGNED_ACT, core_vault::log::log_place(), &1u8)));
    let mark = delete_mark_unit("a", 20, &act_key, world("w1"));
    assert_eq!(b.take(&v, mid("a"), &mark).unwrap().0, Outcome::KeptAsEvidence);
    assert!(b.view().get(&act_key).is_some(), "the row stays");
    assert!(b.view().get(&mark_key_in(TABLE_DELETE_MARK, &act_key)).is_none(), "the mark is not in force");
    assert_eq!(set_aside_rows(&b.view())[0].1.why, words::ROW_PROTECTED, "it is kept aside as evidence");
}

// ---------------------------------------------------------------------------------------------
// Step 3, 1.19, rank 1: late arrivals against delete and erase on two machines not alike
// ---------------------------------------------------------------------------------------------

#[test]
fn the_first_proof_an_erased_row_never_comes_back_on_two_machines_not_alike() {
    let v = Vault::of(&["a", "b", "c"]);
    // A has the pack's declaration and the indexes; B has neither; C is an old copy that was away.
    let mut a = Copy::new("a", true, true);
    let (memo_key, batch) = memo(&a, 10, "m1", "words to be erased");
    a.write(10, batch);
    a.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"kept".to_string())));
    assert!(!a.view().scan(&index::TABLE_ROW, b"").is_empty(), "A indexes the record");

    let before = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    let mut b = Copy::new("b", false, false);
    let mut c = Copy::new("c", false, false);
    b.take_all(&v, mid("a"), &before);
    c.take_all(&v, mid("a"), &before);
    assert!(b.view().get(&memo_key).is_some(), "B carries a row of a kind it does not know");
    assert!(b.store.shown().get(&memo_key).is_none(), "and shows it to nobody");

    // A erases the record: two commits, then the marker that lets Replica carry it on.
    let (_, first) = erase_begin(&a.view(), &a.cx(30), &memo_key).unwrap();
    a.write(30, first);
    let second = purge(&a.view(), &a.cx(31), &memo_key).unwrap();
    a.write(31, second);
    assert!(a.view().get(&memo_key).is_none());
    assert!(a.view().scan(&index::TABLE_ROW, b"").is_empty(), "ME-8: every index entry goes with the purge");
    let carry = a.store.markers(&core_memory::words::WORK_ERASE_CARRY);
    assert_eq!(carry.len(), 1);
    let who = who_else_holds(&a.view(), mid("a"), &v.machines, &world("w1"), &BTreeSet::from([mid("b")]), 0);
    assert_eq!(who.machines[&mid("b")], HolderAnswer::Unknown, "B said nothing of what it holds");
    assert_eq!(who.machines[&mid("c")], HolderAnswer::Unknown, "C cannot be reached");
    let (erase_units, batch) = carry_erase(&a.view(), &carry[0].key, &who, mid("a"), Moment(32)).unwrap();
    a.write(32, batch);
    assert!(!erase_units.is_empty());
    assert!(erase_units.iter().all(|u| matches!(u, Unit::EraseMark(_))));

    // B takes the erase: the bytes go, the mark stays, B confirms.
    let mut thens = Vec::new();
    for u in &erase_units {
        thens.extend(b.take(&v, mid("a"), u).unwrap().1);
    }
    assert!(b.view().get(&memo_key).is_none());
    assert!(thens.contains(&Then::RetireKeys(memo_key.clone())));
    assert!(core_memory::mark_of(&b.view(), &memo_key).is_some_and(|m| matches!(m, core_memory::Mark::Erased { .. })));

    // The late arrival: C's old copy, sent to B and back to A, never brings the row back.
    let late = units_for_peer(&c.view(), &v.machines, &v.full(mid("b")), None);
    let late_memo: Vec<&Unit> = late.iter().filter(|u| matches!(u, Unit::Row(r) if r.key == memo_key)).collect();
    assert_eq!(late_memo.len(), 1);
    assert_eq!(b.take(&v, mid("c"), late_memo[0]).unwrap_err().word, core_memory::words::ROW_ERASED);
    assert_eq!(a.take(&v, mid("c"), late_memo[0]).unwrap_err().word, core_memory::words::ROW_ERASED);
    b.take_all(&v, mid("c"), &late);
    a.take_all(&v, mid("c"), &late);
    assert!(b.view().get(&memo_key).is_none() && a.view().get(&memo_key).is_none());

    // Another machine like B, in the other order: the erase first, then the old copy, then the rest.
    let mut b2 = Copy::new("b", false, false);
    b2.take_all(&v, mid("a"), &erase_units);
    b2.take_all(&v, mid("c"), &late);
    b2.take_all(&v, mid("a"), &before);
    assert!(b2.view().get(&memo_key).is_none());
    assert_eq!(b.travelling(), b2.travelling(), "both orders end equal");
    let shared: Vec<RowKey> = a.travelling().keys().filter(|k| !k.table.is_under(&Name::new("memory.index"))).cloned().collect();
    for k in shared.iter().filter(|k| k.table != TABLE_ERASE_CARRY) {
        assert_eq!(a.travelling().get(k), b.travelling().get(k), "A and B hold the same {k:?}");
    }

    // ME-6: complete in the vault only when every machine that held the bytes confirmed. B held
    // them: it confirms once it has swept its old carriers (memory-20), not in the arriving commit.
    assert!(!carry_progress(&a.view(), &memo_key).unwrap().complete);
    assert!(crate::holding::confirmations(&b.view(), &memo_key).is_empty(), "B has not swept yet");
    assert_eq!(b.sweep_arrived(36), 1, "B confirms after its sweep");
    let back = units_for_peer(&b.view(), &v.machines, &v.full(mid("a")), None);
    let mut confirmed = Vec::new();
    for u in &back {
        if let Ok((_, then)) = a.take(&v, mid("b"), u) {
            confirmed.extend(then);
        }
    }
    assert!(confirmed.contains(&Then::ConfirmErase { asked: memo_key.clone(), machine: mid("b") }));
    assert!(!carry_progress(&a.view(), &memo_key).unwrap().complete, "C has not confirmed, and A has not swept");
    let swept = sweep_done(&a.view(), &a.cx(40), &memo_key).unwrap();
    a.write(40, swept);
    let mine = confirm_here(&a.view(), &memo_key, mid("a"), Moment(41));
    a.write(41, mine);
    c.take_all(&v, mid("a"), &erase_units);
    assert_eq!(c.sweep_arrived(42), 1, "C confirms after its sweep");
    let from_c = units_for_peer(&c.view(), &v.machines, &v.full(mid("a")), None);
    a.take_all(&v, mid("c"), &from_c);
    let progress = carry_progress(&a.view(), &memo_key).unwrap();
    assert_eq!(progress.holders, BTreeSet::from([mid("a"), mid("b"), mid("c")]));
    assert!(progress.complete);
    // Memory's case takes the confirmations one commit at a time.
    let mut n = 0;
    while let Some(batch) = next_memory_confirmation(&a.view(), &a.cx(50 + n), &memo_key).unwrap() {
        a.write(50 + n, batch);
        n += 1;
    }
    assert_eq!(n, 3);
    assert_eq!(presence(&a.view(), &memo_key), Some(PresenceState::ErasedCompleteInVault));
}

// ---------------------------------------------------------------------------------------------
// RP-4, RP-14: a machine behind an erase
// ---------------------------------------------------------------------------------------------

#[test]
fn rp_4_a_machine_behind_an_erase_gets_a_fresh_state_and_never_what_was_erased() {
    let mut v = Vault::of(&["a", "b"]);
    v.machines.set_home(mid("a"));
    let mut a = Copy::new("a", true, true);
    let (memo_key, batch) = memo(&a, 10, "m1", "erased while B was away");
    a.write(10, batch);
    for (n, at) in [("n1", 11), ("n2", 12)] {
        a.write(at, Batch::new().put(Draft::of(note_key(n), NOTE, world("w1"), &format!("{n} on a"))));
    }
    let mut b = Copy::new("b", true, false);
    b.take_all(&v, mid("a"), &units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None));
    let fill = move_copy(&b.view(), mid("a"), BehindMove::Fill, BehindState::Behind, None).unwrap();
    b.write(13, fill);

    // B is away. A erases the record and rewrites n2; B writes n1 (later), n2 (earlier) and n3.
    let (_, first) = erase_begin(&a.view(), &a.cx(30), &memo_key).unwrap();
    a.write(30, first);
    let second = purge(&a.view(), &a.cx(31), &memo_key).unwrap();
    a.write(31, second);
    a.write(60, Batch::new().put(Draft::of(note_key("n2"), NOTE, world("w1"), &"n2 on a, later".to_string())));
    let row = |n: &str, body: &str| Draft::of(note_key(n), NOTE, world("w1"), &body.to_string());
    b.write(50, Batch::new().put(row("n1", "n1 on b, later than a's")));
    b.write(55, Batch::new().put(row("n2", "n2 on b, earlier than a's")));
    b.write(56, Batch::new().put(row("n3", "new on b")));
    let unsent = BTreeSet::from([note_key("n1"), note_key("n2"), note_key("n3")]);
    let behind = move_copy(&b.view(), mid("a"), BehindMove::FallBehindErase, BehindState::BehindErase, None).unwrap();
    b.write(57, behind);

    // Only the home machine sends a fresh state, and what was erased is not in it.
    assert_eq!(fresh_state_for(&b.view(), mid("b"), &v.machines, &v.full(mid("a")), None).unwrap_err().word, words::NOT_HOME);
    let fresh = fresh_state_for(&a.view(), mid("a"), &v.machines, &v.full(mid("b")), None).unwrap();
    assert!(!fresh.iter().any(|u| matches!(u, Unit::Row(r) if r.key == memo_key)), "never sent what was erased");
    assert!(fresh.iter().any(|u| matches!(u, Unit::EraseMark(m) if m.marked() == Some(memo_key.clone()))));

    let taken = take_replacement(&b.view(), mid("a"), &Carriage::whole_vault(), &fresh, &unsent).unwrap();
    b.handle.apply(taken.into_change(&b.stamp(70))).unwrap();
    let view = b.view();
    assert!(view.get(&memo_key).is_none(), "the erased row is gone from the copy that was behind");
    assert!(core_memory::mark_of(&view, &memo_key).is_some(), "and its mark is held");
    assert_eq!(view.get(&note_key("n1")).unwrap().read::<String>().unwrap(), "n1 on b, later than a's", "a write that provably wins is carried over");
    assert_eq!(view.get(&note_key("n2")).unwrap().read::<String>().unwrap(), "n2 on a, later");
    assert!(view.get(&note_key("n3")).is_some(), "a new write of its own is carried over");
    assert_eq!(peer_copy(&view, mid("a")).state, StoredBehind::Behind);
    rp_14_check(&view);
}

/// RP-14: the write that gave way is kept on the machine that made it, for its writer.
fn rp_14_check(view: &Snapshot) {
    let conflicts: Vec<crate::behind::Conflict> = view.scan(&TABLE_CONFLICT, b"").into_iter().filter_map(|(_, r)| r.read_in_form().ok()).collect();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].key, note_key("n2"));
    assert_eq!(conflicts[0].row.read::<String>().unwrap(), "n2 on b, earlier than a's");
}

#[test]
fn rp_14_a_write_that_gives_way_when_a_part_is_replaced_is_kept_for_its_writer() {
    // Shown inside the test of RP-4, where the part is replaced; here the table's row itself.
    assert!(BEHIND_LIFE.allows(BehindState::BehindErase, BehindMove::TakeReplacement));
    assert!(!BEHIND_LIFE.allows(BehindState::Behind, BehindMove::TakeReplacement), "only a copy behind an erase is replaced");
}

// The writer's own held write must survive in the conflict copy, not vanish beside its holders list.
#[test]
fn rp_14_a_held_write_that_gives_way_when_a_part_is_replaced_is_kept_for_its_writer() {
    use core_memory::holders_key;
    use core_rows::memory::{Holders, KIND_HOLDERS};
    let mut b = Copy::new("b", true, true);
    let key = note_key("n2");
    b.write(10, Batch::new()
        .put(Draft::of(key.clone(), NOTE, world("w1"), &"mine, earlier".to_string()))
        .put(Draft::of(holders_key(&key), KIND_HOLDERS, world("w1"), &Holders::of_writer(id("ann")))));
    b.write(11, move_copy(&b.view(), mid("a"), BehindMove::Fill, BehindState::Behind, None).unwrap());
    b.write(12, move_copy(&b.view(), mid("a"), BehindMove::FallBehindErase, BehindState::BehindErase, None).unwrap());
    let taken = take_replacement(&b.view(), mid("a"), &Carriage::whole_vault(), &vec![note_unit("a", 20, "n2", "theirs, later")], &BTreeSet::from([key.clone()])).unwrap();
    b.handle.apply(taken.into_change(&b.stamp(30))).unwrap();
    assert_eq!(b.view().get(&key).unwrap().read::<String>().unwrap(), "theirs, later", "the part is replaced");
    let conflicts: Vec<crate::behind::Conflict> = b.view().scan(&TABLE_CONFLICT, b"").into_iter().filter_map(|(_, r)| r.read_in_form().ok()).collect();
    assert_eq!(conflicts.len(), 1, "the held write that gave way is kept");
    assert_eq!(conflicts[0].key, key);
    assert_eq!(conflicts[0].row.read::<String>().unwrap(), "mine, earlier", "and shown to its writer");
}

// Guards against a giving-way unsent write vanishing instead of being kept for its writer.
#[test]
fn rp_14_an_unsent_write_that_gives_way_is_kept_for_its_writer() {
    let mut b = Copy::new("b", true, true);
    let key = note_key("n2");
    b.write(10, Batch::new().put(Draft::of(key.clone(), NOTE, world("w1"), &"mine, earlier".to_string())));
    b.write(11, move_copy(&b.view(), mid("a"), BehindMove::Fill, BehindState::Behind, None).unwrap());
    b.write(12, move_copy(&b.view(), mid("a"), BehindMove::FallBehindErase, BehindState::BehindErase, None).unwrap());
    let taken = take_replacement(&b.view(), mid("a"), &Carriage::whole_vault(), &vec![note_unit("a", 20, "n2", "theirs, later")], &BTreeSet::from([key.clone()])).unwrap();
    b.handle.apply(taken.into_change(&b.stamp(30))).unwrap();
    assert_eq!(b.view().get(&key).unwrap().read::<String>().unwrap(), "theirs, later", "the part is replaced");
    let conflicts: Vec<crate::behind::Conflict> = b.view().scan(&TABLE_CONFLICT, b"").into_iter().filter_map(|(_, r)| r.read_in_form().ok()).collect();
    assert_eq!(conflicts.len(), 1, "the write that gave way is kept");
    assert_eq!(conflicts[0].key, key);
    assert_eq!(conflicts[0].row.read::<String>().unwrap(), "mine, earlier", "and shown to its writer");
}

// ---------------------------------------------------------------------------------------------
// RP-6, RP-7: what a peer is sent, decided by the machine that sends
// ---------------------------------------------------------------------------------------------

#[test]
fn follow_worlds_places_selects_only_matching_project_and_respects_window_guard() {
    use crate::tests_third_pass::{entity_at, write_as};
    use core_rows::scope::Axis;

    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let w = world("w");
    let alpha = Place { project: Axis::One(id("alpha")), ..w };
    let beta = Place { project: Axis::One(id("beta")), ..w };
    let inside_alpha = Place { facet: Axis::One(id("work")), ..alpha };
    let notes = Batch::new()
        .put(Draft::of(note_key("alpha"), NOTE, inside_alpha, &"first"))
        .put(Draft::of(note_key("beta"), NOTE, beta, &"second"));
    a.write(10, notes);
    let (_, alpha_entity) = entity_at(&mut a, 20, "Ann", alpha);
    let (_, beta_entity) = entity_at(&mut a, 21, "Ben", beta);

    let mut peer = PeerWants {
        level: Level::FollowWorlds,
        since: Some(Moment(15)),
        ..v.full(mid("b"))
    };
    let send = |view: &Snapshot, peer: &PeerWants| {
        units_for_peer(view, &v.machines, peer, None)
            .into_iter()
            .filter_map(|unit| match unit {
                Unit::Row(row) => Some(row.key),
                _ => None,
            })
            .collect::<BTreeSet<_>>()
    };
    let view = a.view();
    let window = send(&view, &peer);
    assert!(window.contains(&alpha_entity) && window.contains(&beta_entity));
    let before = wants_mark(&view, &v.machines, &peer);
    peer.places.insert(alpha);
    assert_ne!(before, wants_mark(&view, &v.machines, &peer));
    let direct = send(&view, &peer);
    peer.places.clear();

    // Change just the places in B's stored word, keeping even its recording time fixed.
    let mut record = |said: &Follows| {
        let batch = say_follows(&a.view(), peer.machine, &peer.carriage, said).unwrap();
        write_as(&mut a, peer.machine, said.at.0, batch);
        a.view()
    };
    let mut said = Follows::nothing(peer.machine, Moment(30));
    let empty = record(&said);
    said.places.insert(alpha);
    let filtered = record(&said);
    assert_ne!(
        wants_mark(&empty, &v.machines, &peer),
        wants_mark(&filtered, &v.machines, &peer)
    );
    let stored = send(&filtered, &peer);
    for keys in [direct, stored] {
        assert!(keys.contains(&note_key("alpha")) && keys.contains(&alpha_entity));
        assert!(!keys.contains(&note_key("beta")) && !keys.contains(&beta_entity));
        assert!(keys.contains(&thin_index_key(&beta_entity)));
    }

    peer.follows.insert(w.world);
    let whole = send(&view, &peer);
    assert!(whole.contains(&note_key("alpha")) && whole.contains(&note_key("beta")));
    assert!(whole.contains(&alpha_entity) && whole.contains(&beta_entity));
}

#[test]
fn follow_worlds_places_storage_compat_roundtrips_and_decodes_legacy_bytes() {
    use core_rows::form;
    use core_rows::scope::Axis;

    #[derive(serde::Serialize)]
    struct LegacyFollows {
        machine: MachineId,
        worlds: BTreeSet<Id>,
        since: Option<Moment>,
        opened: BTreeSet<RowKey>,
        at: Moment,
    }
    let legacy = form::encode(&LegacyFollows {
        machine: mid("b"),
        worlds: BTreeSet::from([id("w1")]),
        since: Some(Moment(10)),
        opened: BTreeSet::from([note_key("open")]),
        at: Moment(20),
    })
    .unwrap();
    let mut follows: Follows = form::decode(&legacy).unwrap();
    assert!(follows.places.is_empty());
    assert_eq!(form::encode(&follows).unwrap(), legacy);

    follows.places.insert(Place { project: Axis::One(id("alpha")), ..world("w2") });
    let stored = form::encode(&follows).unwrap();
    assert_eq!(form::decode::<Follows>(&stored).unwrap(), follows);
}

#[test]
fn rp_6_a_machine_is_sent_only_what_its_grant_admits() {
    let mut v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    a.write(10, Batch::new().put(Draft::of(note_key("w1-old"), NOTE, world("w1"), &"x".to_string())));
    a.write(20, Batch::new().put(Draft::of(note_key("w2-new"), NOTE, world("w2"), &"y".to_string())));
    a.write(21, Batch::new().put(Draft::of(RowKey::new(TAG, b"t".to_vec()), TAG, world("w1"), &"local".to_string())));
    let keys = |units: Vec<Unit>| -> BTreeSet<RowKey> {
        units.into_iter().filter_map(|u| if let Unit::Row(r) = u { Some(r.key) } else { None }).collect()
    };
    let mut wants = v.full(mid("b"));
    assert_eq!(keys(units_for_peer(&a.view(), &v.machines, &wants, None)), BTreeSet::from([note_key("w1-old"), note_key("w2-new")]), "a row of local authority is never sent");
    wants.carriage = Carriage::at(&[world("w1")]);
    assert_eq!(keys(units_for_peer(&a.view(), &v.machines, &wants, None)), BTreeSet::from([note_key("w1-old")]));
    wants.carriage = Carriage::whole_vault();
    wants.level = Level::FollowWorlds;
    wants.follows = BTreeSet::from([id("w2")]);
    assert_eq!(keys(units_for_peer(&a.view(), &v.machines, &wants, None)), BTreeSet::from([note_key("w2-new")]));
    wants.level = Level::RecentMonths;
    wants.since = Some(Moment(15));
    assert_eq!(keys(units_for_peer(&a.view(), &v.machines, &wants, None)), BTreeSet::from([note_key("w2-new")]));
    wants.level = Level::Thin;
    assert!(units_for_peer(&a.view(), &v.machines, &wants, None).is_empty(), "a thin machine keeps no copy");
    // A mark sits at the whole world: a machine that carries one facet of it still gets it.
    let facet = Place { facet: core_rows::scope::Axis::One(id("work")), ..world("w1") };
    let note_in_facet = RowKey::new(NOTE, b"in-facet".to_vec());
    a.write(30, Batch::new().put(Draft::of(note_in_facet.clone(), NOTE, facet, &"f".to_string())));
    let deleted = mark_delete(&a.view(), &note_in_facet, Moment(31)).unwrap();
    a.write(31, deleted);
    wants.level = Level::FullCopy;
    wants.since = None;
    wants.carriage = Carriage::at(&[facet]);
    let sent = units_for_peer(&a.view(), &v.machines, &wants, None);
    assert!(sent.iter().any(|u| matches!(u, Unit::DeleteMark(m) if m.marked() == Some(note_in_facet.clone()))));
    let mut narrow = Vault::of(&["a", "b"]);
    narrow.carries.insert(mid("b"), Carriage::at(&[facet]));
    let mut b = Copy::new("b", true, false);
    for u in &sent {
        assert!(b.take(&narrow, mid("a"), u).is_ok(), "{u:?}");
    }
    // A Grant taken back: nothing new.
    wants.level = Level::FullCopy;
    wants.carriage = Carriage::of(&core_grant::GrantPart::default(), mid("b"));
    assert!(wants.carriage.is_nothing());
    assert!(units_for_peer(&a.view(), &v.machines, &wants, None).is_empty());
    // A machine removed: nothing.
    v.machines.remove(&mid("b"));
    assert!(units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None).is_empty());
    // The receiving side checks its own carriage too.
    let mut v2 = Vault::of(&["a", "b"]);
    v2.carries.insert(mid("b"), Carriage::at(&[world("w2")]));
    let mut b = Copy::new("b", true, false);
    assert_eq!(b.take(&v2, mid("a"), &note_unit("a", 1, "n", "x")).unwrap_err().word, words::NOT_CARRIED_HERE);
    v2.carries.insert(mid("a"), Carriage::at(&[world("w2")]));
    v2.carries.insert(mid("b"), Carriage::whole_vault());
    assert_eq!(b.take(&v2, mid("a"), &note_unit("a", 1, "n", "x")).unwrap_err().word, words::SENDER_MAY_NOT_CARRY);
}

// A machine whose grant was taken back must receive no new acts, catalogue rows or other rows.
#[test]
fn rp_6_a_machine_whose_grant_was_taken_back_is_sent_nothing_new() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let catalogue = RowKey::new(CATALOGUE, b"notes".to_vec());
    a.write(10, Batch::new()
        .put(Draft::of(catalogue.clone(), Name::new("pack.catalogue_entry"), core_vault::log::log_place(), &"a declaration".to_string()))
        .put(Draft::of(note_key("n1"), NOTE, world("w1"), &"x".to_string())));
    let mut wants = v.full(mid("b"));
    assert!(units_for_peer(&a.view(), &v.machines, &wants, Some(&CATALOGUE)).iter().any(|u| matches!(u, Unit::Catalogue(c) if c.key == catalogue)), "admitted, the catalogue row travels");
    wants.carriage = Carriage::nothing();
    assert!(units_for_peer(&a.view(), &v.machines, &wants, Some(&CATALOGUE)).is_empty(), "grant taken back: nothing new is sent");
}

#[test]
fn carriage_of_at_drops_an_expired_compute_permit_and_blocks_send_and_receive() {
    use core_decls::grant::Holder;
    use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
    use core_grant::{Giver, Grant, GrantId, GrantKind, GrantState, Reach};

    let mut gstore = Copy::new("a", true, true);
    let grant_id = GrantId(id("temp-b-grant"));
    let grant = Grant::new(
        grant_id,
        Holder::machine(mid("b").0),
        None,
        [core_machine::powers::HOLD].into_iter().collect(),
        Reach::Vault,
        Giver::Root,
        None,
        GrantKind::ComputePermit { ends: Moment(500) },
    );
    let row = GrantRow::vault(grant, GrantState::Standing);
    let draft = Draft::in_form(
        RowKey::by_id(TABLE_GRANT, grant_id.0),
        KIND_GRANT,
        core_vault::log::log_place(),
        &row,
    )
    .expect("grant draft");
    gstore.write(10, Batch::new().put(draft));
    let (grants, _) = part_from_rows(&gstore.view());

    assert!(Carriage::of_at(&grants, mid("b"), Moment(499)).is_whole_vault());
    assert!(Carriage::of_at(&grants, mid("b"), Moment(500)).is_nothing());

    let mut v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    a.write(10, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"x".to_string())));
    let mut wants = v.full(mid("b"));
    wants.carriage = Carriage::of_at(&grants, mid("b"), Moment(500));
    assert!(units_for_peer(&a.view(), &v.machines, &wants, None).is_empty());

    v.carries.insert(mid("b"), Carriage::of_at(&grants, mid("b"), Moment(500)));
    assert_eq!(
        a.take(&v, mid("b"), &note_unit("b", 501, "n2", "y")).unwrap_err().word,
        words::SENDER_MAY_NOT_CARRY
    );
}

#[test]
fn rp_7_dropping_a_local_copy_is_never_a_delete() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    a.write(10, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"x".to_string())));
    let mut b = Copy::new("b", true, false);
    b.take_all(&v, mid("a"), &units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None));
    let evicted = eviction(&b.view(), &[note_key("n1")]);
    b.write(20, evicted);
    assert!(b.view().get(&note_key("n1")).is_none());
    assert!(b.view().scan(&TABLE_DELETE_MARK, b"").is_empty() && b.view().scan(&TABLE_MARK, b"").is_empty(), "no mark is written");
    let back = units_for_peer(&b.view(), &v.machines, &v.full(mid("a")), None);
    assert!(!back.iter().any(|u| matches!(u, Unit::DeleteMark(_) | Unit::EraseMark(_))));
    a.take_all(&v, mid("b"), &back);
    assert!(a.view().get(&note_key("n1")).is_some(), "the peer keeps its row");
}

// Guards against dropping this machine's copy deleting the peer's own row for good.
#[test]
fn rp_7_dropping_a_local_copy_writes_no_travelling_delete_mark() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    b.write(10, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"x".to_string())));
    b.write(20, eviction(&b.view(), &[note_key("n1")]));
    assert!(b.view().get(&note_key("n1")).is_none(), "the local copy is dropped");
    assert!(b.view().scan(&TABLE_DELETE_MARK, b"").is_empty(), "no delete mark is written");
    let sent = units_for_peer(&b.view(), &v.machines, &v.full(mid("a")), None);
    assert!(!sent.iter().any(|u| matches!(u, Unit::DeleteMark(_) | Unit::EraseMark(_))), "no delete travels to the peer");
}

// ---------------------------------------------------------------------------------------------
// RP-10, RP-11, RP-13
// ---------------------------------------------------------------------------------------------

#[test]
fn rp_10_two_payloads_under_one_identity_are_set_aside_and_never_merged() {
    let v = Vault::of(&["a", "b", "c"]);
    let key = RowKey::new(RECEIPT, b"r1".to_vec());
    let one = Unit::Row(CarriedRow::new(key.clone(), row_by("a", 1, RECEIPT, world("w1"), "one"), MergeRule::ByIdentity, Vec::new()));
    let two = Unit::Row(CarriedRow::new(key.clone(), row_by("c", 2, RECEIPT, world("w1"), "two"), MergeRule::ByIdentity, Vec::new()));
    let mut x = Copy::new("b", true, false);
    let mut y = Copy::new("b", true, false);
    assert_eq!(x.take(&v, mid("a"), &one).unwrap().0, Outcome::Applied);
    assert_eq!(x.take(&v, mid("c"), &two).unwrap().0, Outcome::SetAside);
    y.take(&v, mid("c"), &two).unwrap();
    assert_eq!(y.take(&v, mid("a"), &one).unwrap().0, Outcome::SetAside);
    assert_eq!(x.travelling(), y.travelling(), "the same row stands on both");
    let aside = |c: &Copy| set_aside_rows(&c.view()).into_iter().map(|(_, b)| (b.key, b.row)).collect::<Vec<_>>();
    assert_eq!(aside(&x), aside(&y), "and the same one is set aside");
    assert_eq!(set_aside_rows(&x.view())[0].1.why, words::TWO_PAYLOADS_ONE_IDENTITY);
    // An exact repeat is unchanged.
    assert_eq!(x.take(&v, mid("a"), &one).unwrap().0, Outcome::Unchanged);
    // A person re-links the other: it stands, the one it replaced is set aside in its turn.
    let (aside_key, body) = set_aside_rows(&x.view()).remove(0);
    let taken = relink(&x.view(), &aside_key).unwrap();
    x.handle.apply(taken.into_change(&x.stamp(9))).unwrap();
    assert_eq!(x.view().get(&key).unwrap(), body.row);
    let (aside_key, _) = set_aside_rows(&x.view()).remove(0);
    let dropped = drop_set_aside(&x.view(), &aside_key).unwrap();
    x.write(10, dropped);
    assert!(set_aside_rows(&x.view()).is_empty());
    assert_eq!(drop_set_aside(&x.view(), &aside_key).unwrap_err().word, words::NOTHING_SET_ASIDE);
}

#[test]
fn rp_11_a_machine_says_caught_up_only_after_both_sides_compared() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let (_, batch) = memo(&a, 10, "m1", "words");
    a.write(10, batch);
    a.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"x".to_string())));
    let mut b = Copy::new("b", false, false);
    let fill = move_copy(&b.view(), mid("a"), BehindMove::Fill, BehindState::Behind, None).unwrap();
    b.write(1, fill);
    let digest_a = || holding_digest(&units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None));
    let digest_b = |b: &Copy| holding_digest(&units_for_peer(&b.view(), &v.machines, &v.full(mid("b")), None));
    let not_yet = exchanged(&b.view(), mid("a"), digest_b(&b), digest_a(), Moment(2)).unwrap();
    b.write(2, not_yet);
    assert_eq!(caught_up(&b.view(), mid("a")).unwrap_err().word, words::NOT_COMPARED);
    b.take_all(&v, mid("a"), &units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None));
    assert_eq!(digest_b(&b), digest_a(), "after the exchange both hold the same, a kind B does not know included");
    let done = exchanged(&b.view(), mid("a"), digest_b(&b), digest_a(), Moment(3)).unwrap();
    b.write(3, done);
    assert!(caught_up(&b.view(), mid("a")).is_ok());
    assert_eq!(peer_copy(&b.view(), mid("a")).compared_at, Some(Moment(3)));
}

// ---------------------------------------------------------------------------------------------
// The refusals of step 2's table
// ---------------------------------------------------------------------------------------------

#[test]
fn a_row_of_local_authority_is_never_replaced_or_removed_by_a_peer() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let tag = RowKey::new(TAG, b"t".to_vec());
    b.write(1, Batch::new().put(Draft::of(tag.clone(), TAG, world("w1"), &"mine".to_string())));
    let replace = Unit::Row(CarriedRow::new(tag.clone(), row_by("a", 99, TAG, world("w1"), "theirs"), MergeRule::LaterStamp, Vec::new()));
    assert_eq!(b.take(&v, mid("a"), &replace).unwrap_err().word, words::LOCAL_AUTHORITY);
    assert_eq!(b.take(&v, mid("a"), &delete_mark_unit("a", 99, &tag, world("w1"))).unwrap_err().word, words::LOCAL_AUTHORITY);
    assert_eq!(b.view().get(&tag).unwrap().read::<String>().unwrap(), "mine");
}

#[test]
fn a_secrets_custody_row_is_not_revoked_by_a_peers_marker_alone() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let custody = RowKey::new(core_secret::custody::TABLE_CUSTODY, b"k".to_vec());
    let mark = delete_mark_unit("a", 9, &custody, world("w1"));
    assert_eq!(b.take(&v, mid("a"), &mark).unwrap_err().word, words::CUSTODY_NEEDS_ACT);
}

#[test]
fn a_replayed_purge_under_a_hold_is_refused() {
    let mut v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    b.take(&v, mid("a"), &note_unit("a", 1, "n1", "held")).unwrap();
    v.under_hold.insert(note_key("n1"));
    let mark = delete_mark_unit("a", 9, &note_key("n1"), world("w1"));
    assert_eq!(b.take(&v, mid("a"), &mark).unwrap_err().word, words::PURGE_UNDER_HOLD);
    assert!(b.view().get(&note_key("n1")).is_some(), "the row stays while the hold stands");
    v.under_hold.clear();
    assert_eq!(b.take(&v, mid("a"), &mark).unwrap().0, Outcome::Applied, "the sender's next try lands when the hold has ended");
    assert!(b.view().get(&note_key("n1")).is_none());
}

/// The rule the tests hand Replica for a catalogue row's pins: the row's own digest is among them (Pack's rule, which
/// reads the row, is the Gate's to hand).
pub(crate) fn proved_by_its_digest(_: &RowKey, row: &Row, pins: &BTreeSet<[u8; 32]>) -> bool {
    pins.contains(&core_base::fingerprint::file_hash(&row.body))
}

#[test]
fn a_catalogue_row_is_proved_by_its_digest_and_builds_the_tables_again() {
    let mut v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", false, false);
    let key = RowKey::new(Name::new("pack.catalogue"), b"notes".to_vec());
    let row = row_by("a", 1, Name::new("pack.catalogue_entry"), core_vault::log::log_place(), "declaration of notes 1.0");
    let good = CatalogueUnit::new(key.clone(), row.clone());
    let mut tampered = good.clone();
    tampered.row.body = postcard::to_allocvec(&"another declaration".to_string()).unwrap();
    assert_eq!(b.take(&v, mid("a"), &Unit::Catalogue(tampered)).unwrap_err().word, words::CATALOGUE_DIGEST);
    v.pins.insert(key.clone(), BTreeSet::from([[9; 32]]));
    assert_eq!(b.take(&v, mid("a"), &Unit::Catalogue(good.clone())).unwrap_err().word, words::CATALOGUE_DIGEST);
    v.pins.insert(key.clone(), BTreeSet::from([good.pinned]));
    assert_eq!(b.take(&v, mid("a"), &Unit::Catalogue(good.clone())).unwrap(), (Outcome::Applied, vec![Then::RebuildTables]));
    assert_eq!(b.take(&v, mid("a"), &Unit::Catalogue(good)).unwrap(), (Outcome::Unchanged, vec![]));
}

// ---------------------------------------------------------------------------------------------
// What each machine holds; the path; the predicted level
// ---------------------------------------------------------------------------------------------

#[test]
fn who_else_holds_counts_an_unreachable_machine_and_a_saved_copy_as_unknown() {
    let v = Vault::of(&["a", "b", "c", "d"]);
    let mut a = Copy::new("a", true, true);
    let holding = |m: &str, level: u8, compared: bool| Holding {
        machine: mid(m),
        level: Residence(level),
        carriage: Carriage::whole_vault(),
        compared_at: compared.then_some(Moment(5)),
    };
    for h in [holding("b", 6, true), holding("c", 2, false), holding("d", 6, true)] {
        let batch = record_holding(&a.view(), &h);
        a.write(1, batch);
    }
    let reach = BTreeSet::from([mid("b"), mid("c")]);
    let who = who_else_holds(&a.view(), mid("a"), &v.machines, &world("w1"), &reach, 0);
    assert_eq!(who.machines[&mid("b")], HolderAnswer::Holds);
    assert_eq!(who.machines[&mid("c")], HolderAnswer::Unknown, "a shallow copy may or may not hold it");
    assert_eq!(who.machines[&mid("d")], HolderAnswer::Unknown, "a machine that cannot be reached counts as unknown");
    assert_eq!(who.verdict, LastCopy::RecoverableElsewhere);
    assert_eq!(who.must_confirm(), BTreeSet::from([mid("b"), mid("c"), mid("d")]));
    let lone = Vault::of(&["a", "e"]);
    let thin = record_holding(&a.view(), &holding("e", 1, false));
    a.write(2, thin);
    let reach = BTreeSet::from([mid("e")]);
    assert_eq!(who_else_holds(&a.view(), mid("a"), &lone.machines, &world("w1"), &reach, 0).verdict, LastCopy::IntentionallyTheLast);
    assert_eq!(who_else_holds(&a.view(), mid("a"), &lone.machines, &world("w1"), &reach, 1).verdict, LastCopy::Unknown, "an old backup counts as unknown");
}

#[test]
fn the_path_is_a_port_and_a_retry_is_a_due_row_of_the_schedule() {
    let mut port = MemoryPort::new();
    let u = encode(&note_unit("a", 1, "n1", "x"));
    port.cut(mid("b"));
    assert_eq!(port.send(mid("a"), mid("b"), vec![u.clone()]).unwrap_err().word, words::PEER_UNREACHABLE);
    let mut a = Copy::new("a", true, true);
    let arming = core_schedule::Arming { now: Moment(100), place: world("w1"), this_copy: a.me.0, armed_by: None };
    let batch = retry_exchange(&a.view(), mid("b"), words::PEER_UNREACHABLE, &core_schedule::InForce::new(), &arming).unwrap();
    a.write(100, batch);
    assert_eq!(a.view().scan(&core_schedule::TABLE_DUE, b"").len(), 1, "the retry is one due row");
    port.mend(mid("b"));
    port.send(mid("a"), mid("b"), vec![u.clone(), u.clone()]).unwrap();
    assert_eq!(port.waiting_for(mid("b")), 2);
    assert_eq!(port.take(mid("b")), vec![(mid("a"), u.clone()), (mid("a"), u)]);
    assert!(port.take(mid("b")).is_empty());
    assert_eq!(jobs()[0].name, crate::path::JOB_RETRY_EXCHANGE);
}

#[test]
fn the_predicted_level_asks_memorys_graph_walk() {
    let mut a = Copy::new("a", true, true);
    let contact = core_memory::kinds().into_iter().find(|k| k.name == KIND_CONTACT).unwrap();
    let edge = core_memory::kinds().into_iter().find(|k| k.name == core_memory::shapes::KIND_EDGE).unwrap();
    let (e1, e2) = (EntityId::of(&[b"e1"]), EntityId::of(&[b"e2"]));
    for (e, name) in [(e1, "one"), (e2, "two")] {
        let batch = put_entity(&a.view(), &contact, &a.cx(1), e, world("w1"), &EntityBody::new(KIND_CONTACT, name), &[]).unwrap();
        a.write(1, batch);
    }
    let new = NewEdge { from: e1, to: e2, relation: Name::new("knows"), weight: 1.0, place: world("w1"), level: 0, written_from: Vec::new() };
    let batch = put_edge(&a.view(), &edge, &a.cx(2), new).unwrap();
    a.write(2, batch);
    let scope = ScopeValue { reader: a.me.0, at: Moment(3), sights: vec![Sight { place: world("w1"), window: Window::ALWAYS, floor: 9 }] };
    let predicted = predict(&a.view(), &scope, &[e1.0], 3, 10);
    assert!(predicted.contains(&core_memory::entity_key(e2)), "{predicted:?}");
    let nothing = ScopeValue::nothing(a.me.0, Moment(3));
    assert!(predict(&a.view(), &nothing, &[e1.0], 3, 10).iter().all(|k| k != &core_memory::entity_key(e2)), "what the machine may not hold is not predicted");
}

// Guards: a removed machine's rows landing as live content after its power was taken back.
#[test]
fn a_row_from_a_machine_not_in_the_vault_is_refused() {
    let mut v = Vault::of(&["a", "b", "c"]);
    v.machines.remove(&mid("c"));
    let mut b = Copy::new("b", true, false);
    assert_eq!(b.take(&v, mid("c"), &note_unit("c", 10, "n1", "x")).unwrap_err().word, words::SENDER_REMOVED, "the sender is not in the vault");
    assert_eq!(b.take(&v, mid("a"), &note_unit("a", 10, "n1", "x")).unwrap().0, Outcome::Applied, "the same row from a machine in the vault lands");
}

mod replay_properties {
    use super::*;
    use crate::delete_order_tests::{act, delete, mark, mark_unit, put};
    use crate::versions_beside::{KeyState, join_states, winner_and_beside};
    use proptest::prelude::*;
    use proptest::test_runner::RngSeed;

    proptest! {
        #![proptest_config(ProptestConfig {
            rng_seed: RngSeed::Fixed(0x5250_2301),
            ..ProptestConfig::default()
        })]

        // RP-11: the last successful comparison belongs to one peer, not to the copy as a whole.
        #[test]
        fn interleaved_exchanges_keep_separate_comparison_histories(
            rounds in prop::collection::vec((0usize..2, any::<bool>()), 2..14),
        ) {
            let mut c = Copy::new("here", true, false);
            let peers = [mid("a"), mid("b")];
            let mut current = [false; 2];
            let mut last = [None; 2];
            for peer in peers {
                c.write(1, move_copy(&c.view(), peer, BehindMove::Fill, BehindState::Behind, None).unwrap());
            }
            for (i, (p, equal)) in rounds.into_iter().enumerate() {
                let at = 2 * i as u64 + 2;
                if current[p] {
                    let changed = move_copy(&c.view(), peers[p], BehindMove::Change, BehindState::Behind, None).unwrap();
                    c.write(at, changed);
                    prop_assert!(caught_up(&c.view(), peers[p]).is_err());
                }
                let theirs = if equal { id("ours") } else { id("different") };
                let batch = exchanged(&c.view(), peers[p], id("ours"), theirs, Moment(at + 1)).unwrap();
                c.write(at + 1, batch);
                current[p] = equal;
                if equal {
                    last[p] = Some(Moment(at + 1));
                }
                for (j, peer) in peers.iter().enumerate() {
                    prop_assert_eq!(caught_up(&c.view(), *peer).is_ok(), current[j]);
                    prop_assert_eq!(peer_copy(&c.view(), *peer).compared_at, last[j]);
                }
            }
        }

        // An acknowledgement prepared before a missed erase must not overwrite BehindErase.
        #[test]
        fn late_comparison_cannot_stand_in_for_replacement(at in 2u64..1_000_000, equal in any::<bool>()) {
            let mut c = Copy::new("here", true, false);
            let peer = mid("other");
            c.write(1, move_copy(&c.view(), peer, BehindMove::Fill, BehindState::Behind, None).unwrap());
            let old = c.view();
            let theirs = if equal { id("ours") } else { id("different") };
            let late = exchanged(&old, peer, id("ours"), theirs, Moment(at)).unwrap();
            c.write(at + 1, move_copy(&old, peer, BehindMove::FallBehindErase, BehindState::BehindErase, None).unwrap());
            let change = Change::from_batch(late, &c.stamp(at + 2));
            prop_assert_eq!(c.handle.apply(change).unwrap_err().word, core_rows::store::words::STALE);
            prop_assert_eq!(peer_copy(&c.view(), peer).state, StoredBehind::BehindErase);
            prop_assert!(exchanged(&c.view(), peer, id("ours"), id("ours"), Moment(at + 3)).is_err());
            let replace = move_copy(&c.view(), peer, BehindMove::TakeReplacement, BehindState::Behind, None).unwrap();
            c.write(at + 4, replace);
            prop_assert!(caught_up(&c.view(), peer).is_err());
            c.write(at + 5, exchanged(&c.view(), peer, id("ours"), id("ours"), Moment(at + 5)).unwrap());
            prop_assert_eq!(peer_copy(&c.view(), peer).compared_at, Some(Moment(at + 5)));
        }

        #[test]
        fn repeated_delete_and_rewrite_advances_even_when_the_clock_rewinds(
            clocks in prop::collection::vec((1u64..32, 1u64..32), 2..7),
        ) {
            let mut c = Copy::new("a", true, false);
            let key = note_key("n1");
            let mut expected = 1;
            act(&mut c, expected, put("first"));
            for (remove, write) in clocks {
                let batch = delete(&c, &key);
                act(&mut c, remove, batch);
                let through = remove.max(expected);
                let tombstone = DeleteMark { at: Moment(through), by_stamp: true };
                prop_assert_eq!(mark(&c), Some(tombstone));
                prop_assert!(c.view().get(&key).is_none());
                expected = write.max(through + 1);
                act(&mut c, write, put("back"));
                let live = c.view().get(&key).unwrap();
                prop_assert_eq!(live.stamp.when, Moment(expected));
                prop_assert_eq!(mark(&c), Some(tombstone));
                prop_assert!(!tombstone.keeps_out(&live.stamp));
            }
        }

        // RP-2: the winning stamp is independent of delivery order, even at equal moments.
        #[test]
        fn redelivered_notes_keep_the_winner_at_every_prefix(
            times in prop::array::uniform4(1u64..6),
            order in prop::collection::vec(0usize..4, 1..10),
        ) {
            let v = Vault::of(&["here", "a", "b", "c", "d"]);
            let mut c = Copy::new("here", true, false);
            let machines = ["a", "b", "c", "d"];
            let mut winner = None;
            for i in order.into_iter().chain(0..4) {
                let m = machines[i];
                let unit = note_unit(m, times[i], "n1", m);
                let candidate = (times[i], id(m), m);
                let newer = Some(candidate) > winner;
                winner = winner.max(Some(candidate));
                let outcome = c.take(&v, mid(m), &unit).unwrap().0;
                prop_assert_eq!(outcome, if newer { Outcome::Applied } else { Outcome::Unchanged });
                prop_assert_eq!(c.take(&v, mid(m), &unit).unwrap().0, Outcome::Unchanged);
                let (at, _, source) = winner.unwrap();
                prop_assert_eq!(c.view().get(&note_key("n1")), Some(row_by(source, at, NOTE, world("w1"), source)));
            }
        }

        #[test]
        fn joined_mark_rejects_exactly_the_union_of_deleted_times(
            marks in prop::collection::vec((any::<u64>(), 0u8..5), 2..9),
            probe in any::<u64>(),
        ) {
            let key = mark_key_in(TABLE_DELETE_MARK, &note_key("n1"));
            let mut rows = marks.iter().map(|&(at, kind)| {
                let Unit::DeleteMark(unit) = mark_unit("a", at, kind != 0) else { unreachable!() };
                unit.mark
            });
            let mut held = rows.next().unwrap();
            for arriving in rows {
                match merge_rows(MergeRule::StrongerMark, &key, &held, &arriving).unwrap() {
                    Merged::Keep => (),
                    Merged::Take(row) => held = row,
                    Merged::SetAside { .. } => unreachable!(),
                }
            }
            let joined: DeleteMark = held.read_in_form().unwrap();
            let latest = marks.iter().map(|m| m.0).max().unwrap();
            for t in [probe, latest, latest.saturating_add(1)] {
                let stamp = row_by("b", t, NOTE, world("w1"), "test").stamp;
                prop_assert_eq!(joined.keeps_out(&stamp), marks.iter().any(|&(at, kind)| kind == 0 || t <= at));
            }
        }

        // Replay an older full copy after settling only the writes the editor had seen.
        #[test]
        fn partial_settlement_preserves_only_unobserved_siblings_on_replay(
            observed in prop::collection::vec(any::<bool>(), 1..8),
            at in 1u64..1_000_000,
        ) {
            let mut before = KeyState::default();
            let mut edited = KeyState::default();
            let mut survivors = BTreeSet::new();
            for (i, seen) in observed.into_iter().enumerate() {
                let name = format!("peer-{i}");
                let row = row_by(&name, at, NOTE, world("w1"), &name);
                let version = VersionId::of_row(&row);
                before.record(version.machine, version.moment);
                before.versions.insert(version, row);
                if seen {
                    edited.record(version.machine, version.moment);
                } else {
                    survivors.insert(version);
                }
            }
            let new = row_by("here", at + 1, NOTE, world("w1"), "resolved");
            let winner = VersionId::of_row(&new);
            edited.record(winner.machine, winner.moment);
            edited.versions.insert(winner, new);
            let merged = join_states(&edited, &before, |_| true);
            let (live, beside) = winner_and_beside(&merged);
            prop_assert_eq!(live.map(|p| p.0), Some(winner));
            prop_assert_eq!(beside.into_iter().map(|p| p.0).collect::<BTreeSet<_>>(), survivors);
            prop_assert_eq!(join_states(&merged, &before, |_| true), merged);
        }
    }
}
