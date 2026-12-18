//! Tests of the commit door, over `Store::open_in_memory()` and a Gate made by hand.

use super::*;
use crate::folded::Folded;
use crate::kinds::{KIND_CALL, TABLE_CALL};
use crate::types::{ActHeader, CallId, CallReq, Clock, Ports};
use crate::verbs::VerbTable;
use crate::words as gate_words;
use core_base::fingerprint::Purpose;
use core_decls::grant::{Holder, HolderKind};
use core_pack_api::{BodyForm, Declaration, EffectDecl, VerbDecl, Version};
use core_pack::Tables;
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, Marker, RowKey, Shape, View, Want};
use core_store::Store;
use std::sync::Arc;

const P: Purpose = Purpose::new("test.g5");

const NOTES: Name = Name::new("notes");
const NOTES_NOTE: Name = Name::new("notes.note");
const NOTES_MEMO: Name = Name::new("notes.memo");
const NOTES_WRITE: Name = Name::new("notes.write");
const NOTES_READ: Name = Name::new("notes.read");
const OTHER: Name = Name::new("other");
const OTHER_THING: Name = Name::new("other.thing");
const WORK_NOTES: Name = Name::new("notes.reindex");

const CADENCE: Name = Name::new("gate.trial_cadence");
const JOB: Name = Name::new("gate.trial_job");

fn id(text: &str) -> Id {
    Id::of(P, &[text.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("world"))
}

fn person(text: &str) -> Holder {
    Holder { kind: HolderKind::Person, id: id(text) }
}

fn every(ms: i64) -> core_decls::setting::Value {
    core_decls::setting::Value::Map([("every_ms".to_string(), core_decls::setting::Value::Int(ms))].into_iter().collect())
}

fn core_declaration() -> Declaration {
    let mut d = Declaration::new(core_pack::CORE, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.kinds = [
        crate::kinds::kinds(),
        core_grant::kinds(),
        core_memory::kinds(),
        core_setting::kinds(),
        core_schedule::kinds(),
    ]
    .concat();
    let hook = core_decls::setting::ChangeHook { jobs_armed_again: vec![JOB], waits_cleared: Vec::new() };
    d.keys = vec![
        core_decls::setting::KeyDecl::new(CADENCE, every(60_000), every(60_000), core_decls::setting::CompareRule::NotComparable)
            .on_change(hook),
    ];
    d.keys.extend(core_store::setting_keys());
    d.jobs = vec![core_decls::schedule::JobDecl::new(JOB, core_decls::schedule::When::Setting(CADENCE))];
    d
}

fn pack(name: Name, kinds: Vec<KindDecl>, verbs: Vec<VerbDecl>) -> Declaration {
    let mut d = Declaration::new(name.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = kinds;
    let effect = Name::parse(&format!("{name}.effect")).expect("a name");
    d.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
    d.verbs = verbs
        .into_iter()
        .map(|mut v| {
            if v.is_write() {
                v.effects = vec![effect.clone()];
            }
            v
        })
        .collect();
    d
}

fn write_verb(name: Name) -> VerbDecl {
    VerbDecl::write(
        name,
        Name::new("notes.input"),
        Name::new("notes.output"),
        Name::new("checkin.class.reversible_work"),
        core_pack_api::Undo::Unstated,
        &[],
    )
}

fn tables() -> Tables {
    let mut memo = KindDecl::new(NOTES_MEMO, core_rows::memory::TABLE_RECORD, Shape::Record);
    memo.indexed = core_rows::store::Indexed { words: true, vector: false, graph: false };
    let notes = pack(
        NOTES,
        vec![KindDecl::new(NOTES_NOTE, NOTES_NOTE, Shape::Table), memo],
        vec![write_verb(NOTES_WRITE), VerbDecl::read(NOTES_READ, Name::new("notes.input"), Name::new("notes.output"))],
    );
    let other = pack(OTHER, vec![KindDecl::new(OTHER_THING, OTHER_THING, Shape::Table)], Vec::new());
    crate::tables::put_together(&core_declaration(), &[notes, other]).expect("the trial tables put together")
}

pub(super) fn gate() -> Gate {
    let (store, handle) = Store::open_in_memory();
    Gate::from_parts(
        store,
        handle,
        core_secret::Keystore::default(),
        Folded::empty(),
        Arc::new(tables()),
        Arc::new(VerbTable::default()),
        id("machine"),
        core_rows::replica::CopyState { storage: id("copy"), joined: true },
        Ports::default(),
    )
}

pub(super) fn times(at: u64) -> Times {
    Times { recording: Moment(at), authority: Moment(at) }
}

fn header(call: &str, verb: Name) -> ActHeader {
    ActHeader {
        call: CallId(id(call)),
        verb,
        actor: person("ada"),
        for_whom: person("ada"),
        place: place(),
        under: vec![id("grant")],
        origin: Origin::Host,
        proved: None,
    }
}

pub(super) fn plan(call: &str, end: ReceiptEnd, batch: Batch) -> CommitPlan {
    CommitPlan {
        header: header(call, NOTES_WRITE),
        end,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    }
}

pub(super) fn note(key: &str, text: &str) -> Draft {
    Draft::of(RowKey::new(NOTES_NOTE, key.as_bytes()), NOTES_NOTE, place(), &text.to_string())
}

fn request(call: &str, input: &[u8]) -> CallReq {
    CallReq {
        call: CallId(id(call)),
        verb: NOTES_WRITE,
        input: input.to_vec(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place: place(),
    }
}

// ---------------------------------------------------------------------------------------------
// GA-1
// ---------------------------------------------------------------------------------------------

/// GA1 (a Store effect lands with its receipt, in one commit) and GA11 (the receipt keeps ids and no content).
#[test]
fn ga_1_a_landed_act_has_its_receipt_in_the_same_commit() {
    let mut g = gate();
    let done = commit_at(&mut g, plan("c1", ReceiptEnd::Applied, Batch::new().put(note("a", "first"))), times(10))
        .expect("the act lands");
    let view = g.store.snapshot();
    assert_eq!(view.seq(), done.committed.seq, "one commit");
    let row = view.get(&RowKey::new(NOTES_NOTE, b"a".to_vec())).expect("the row is there");
    let receipt = read_receipt(&view, &done.receipt.id).expect("the receipt is there at the same seq");
    assert_eq!(receipt, done.receipt);
    assert_eq!(row.stamp.basis, receipt.id.0, "the row's basis is its receipt");
    assert_eq!(row.stamp.who, person("ada").id);
    assert_eq!(row.stamp.when, Moment(10));
    assert_eq!(row.stamp.machine, id("machine"));
    assert_eq!(receipt.changed, vec![RowKey::new(NOTES_NOTE, b"a".to_vec())], "keys, never content");
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    // The receipt holds no row's content.
    let raw = view.get(&receipt_key(&receipt.id)).expect("a receipt row");
    assert!(!raw.body.windows(5).any(|w| w == b"first"));
    // The live folded state moved with the commit, and the proof of it is kept.
    assert_eq!(g.folded.store_seq, done.committed.seq);
    assert_eq!(g.writer.last_proof().map(|p| p.seq()), Some(done.committed.seq));
}

/// GA1: a refusal has a receipt of its own, and nothing the act asked for is applied.
#[test]
fn ga_1_a_refused_act_has_a_receipt_and_none_of_its_rows() {
    let mut g = gate();
    let mut refused = plan("c2", ReceiptEnd::Refused, Batch::new());
    refused.word = Some(Name::new("grant.missing_power"));
    let done = commit_at(&mut g, refused, times(11)).expect("the refusal's receipt lands");
    let view = g.store.snapshot();
    assert!(view.scan(&NOTES_NOTE, b"").is_empty(), "nothing of the act");
    let receipt = read_receipt(&view, &done.receipt.id).expect("the refusal has its receipt");
    assert_eq!(receipt.end, ReceiptEnd::Refused);
    assert_eq!(receipt.word, Some(Name::new("grant.missing_power")));
    assert!(receipt.changed.is_empty());
    assert!(find_call(&view, &CallId(id("c2"))).is_none(), "a refusal is not kept");

    // A refusal that carries an answer or an arriving row is not a refusal: nothing lands.
    let mut bad = plan("c3", ReceiptEnd::Refused, Batch::new());
    bad.keep_answer = Some(b"out".to_vec());
    let before = g.store.snapshot().seq();
    let refusal = commit_at(&mut g, bad, times(12)).expect_err("refused");
    assert_eq!(refusal.word, words::REFUSAL_WITH_EFFECT);
    assert_eq!(g.store.snapshot().seq(), before);
}

#[test]
fn a_plan_whose_signed_act_the_fold_refuses_is_refused_whole() {
    let mut g = gate();
    let key = g.keystore.generate();
    let signer = g.keystore.public(&key).expect("the key is kept");
    let body = core_vault::ActBody {
        vault: None,
        kind: Name::new("grant.give"),
        payload: Vec::new(),
        signer,
        seq: 1,
        parents: Vec::new(),
        at: Moment(1),
        actor: None,
    };
    let act = core_vault::SignedAct::sign(body, &g.keystore, &key).expect("signed");
    let mut with_act = plan("c4", ReceiptEnd::Applied, Batch::new().put(note("a", "x")));
    with_act.acts = vec![act];
    // The fold is built now: an act of a kind of Grant's, with no vault and no first act before
    // it, is refused by the frame, and the whole plan with it.
    let refusal = commit_at(&mut g, with_act, times(13)).expect_err("the fold step refuses");
    assert_eq!(refusal.word, Name::new("vault.vault_missing"));
    let view = g.store.snapshot();
    assert_eq!(view.seq(), 0, "nothing landed: not the row, not the receipt");
    assert_eq!(g.folded.store_seq, 0);
}

// ---------------------------------------------------------------------------------------------
// GA-3
// ---------------------------------------------------------------------------------------------

/// GA23 at the commit door: the key of an applied call is never deleted (the same request finds its first answer,
/// another request is refused); only a refusal or a drop ends an open stage of the same request.
#[test]
fn ga_3_the_key_of_a_call_and_its_three_cases() {
    let mut g = gate();
    let actor = person("ada");
    let req = request("c5", b"input");
    let digest = request_digest(&req, &actor);
    let mut first = plan("c5", ReceiptEnd::Applied, Batch::new().put(note("a", "x")));
    first.keep_answer = Some(b"answer".to_vec());
    let done = commit_call_at(&mut g, first, times(20), digest).expect("lands");

    // 1. The same id and the same request: the first answer, and nothing more to write.
    let view = g.store.snapshot();
    let kept = find_call(&view, &req.call).expect("the call is kept");
    assert!(same_request(&kept, &req, &actor));
    assert_eq!(kept.answer.as_deref(), Some(&b"answer"[..]));
    assert_eq!(kept.end, ReceiptEnd::Applied);
    assert_eq!(kept.receipt, done.receipt.id);
    assert!(done.receipt.changed.contains(&RowKey::by_id(TABLE_CALL, req.call.0)));
    // A second commit of the same applied call is refused by the door too, and writes nothing.
    let again = commit_call_at(&mut g, plan("c5", ReceiptEnd::Applied, Batch::new()), times(21), digest);
    assert_eq!(again.expect_err("applied already").word, words::ALREADY_APPLIED);
    assert_eq!(g.store.snapshot().seq(), view.seq());

    // 2. The same id with another request: refused.
    let other = request("c5", b"other input");
    assert!(!same_request(&kept, &other, &actor));
    assert!(!same_request(&kept, &req, &person("bob")), "another actor is another request");
    let reused = commit_call_at(&mut g, plan("c5", ReceiptEnd::Held, Batch::new()), times(22), request_digest(&other, &actor));
    assert_eq!(reused.expect_err("reused").word, gate_words::CALL_ID_REUSED);

    // 3. A refusal is not kept: the same request may run again.
    let req6 = request("c6", b"input");
    let d6 = request_digest(&req6, &actor);
    commit_call_at(&mut g, plan("c6", ReceiptEnd::Refused, Batch::new()), times(23), d6).expect("a receipt");
    assert!(find_call(&g.store.snapshot(), &req6.call).is_none());
    commit_call_at(&mut g, plan("c6", ReceiptEnd::Applied, Batch::new().put(note("b", "y"))), times(24), d6)
        .expect("runs again");

    // A held act's key stays open until it ends. A drop keeps Dropped
    // on gate.call, so a repeat is told how it ended.
    let req7 = request("c7", b"input");
    let d7 = request_digest(&req7, &actor);
    commit_call_at(&mut g, plan("c7", ReceiptEnd::Held, Batch::new()), times(25), d7).expect("held");
    assert_eq!(find_call(&g.store.snapshot(), &req7.call).map(|k| k.end), Some(ReceiptEnd::Held));
    let drop = commit_call_at(
        &mut g,
        plan("c7", ReceiptEnd::Dropped, Batch::new()),
        times(26),
        d7,
    )
    .expect("dropped");
    let kept7 = find_call(&g.store.snapshot(), &req7.call).expect("kept");
    assert_eq!(kept7.end, ReceiptEnd::Dropped);
    assert!(kept7.answer.is_none());
    assert_eq!(kept7.receipt, drop.receipt.id);
    assert!(same_request(&kept7, &req7, &actor));

    // A verb whose answer is not kept leaves the digest and no answer.
    let req8 = request("c8", b"input");
    commit_call_at(&mut g, plan("c8", ReceiptEnd::Applied, Batch::new()), times(27), request_digest(&req8, &actor))
        .expect("lands");
    let kept8 = find_call(&g.store.snapshot(), &req8.call).expect("kept");
    assert!(kept8.answer.is_none() && same_request(&kept8, &req8, &actor));
    let row = g.store.snapshot().get(&RowKey::by_id(TABLE_CALL, req8.call.0)).expect("a row");
    assert_eq!(row.kind, KIND_CALL);
}

// ---------------------------------------------------------------------------------------------
// GA-6
// ---------------------------------------------------------------------------------------------

/// GA6: a write whose expectations no longer match the store is refused whole; no part of it is applied or merged.
#[test]
fn ga_6_a_stale_batch_lands_nothing_not_even_the_receipt_of_applied() {
    let mut g = gate();
    commit_at(&mut g, plan("c9", ReceiptEnd::Applied, Batch::new().put(note("a", "one"))), times(30)).expect("lands");
    let seq = g.store.snapshot().seq();
    let folded_before = g.folded.store_seq;
    // The body expected the row absent; it is there now.
    let stale = plan(
        "c10",
        ReceiptEnd::Applied,
        Batch::new().expect(RowKey::new(NOTES_NOTE, b"a".to_vec()), Expected::Absent).put(note("a", "two")),
    );
    let refusal = commit_at(&mut g, stale.clone(), times(31)).expect_err("stale");
    assert_eq!(refusal.word, gate_words::STALE);
    let view = g.store.snapshot();
    assert_eq!(view.seq(), seq, "nothing landed");
    assert_eq!(g.folded.store_seq, folded_before, "nothing of the Gate's state moved");
    assert_eq!(g.writer.last_proof().map(|p| p.seq()), Some(seq));
    assert_eq!(view.get(&RowKey::new(NOTES_NOTE, b"a".to_vec())).and_then(|r| r.read::<String>()), Some("one".into()));

    // The stale refusal's receipt is a second, small commit with nothing of the batch.
    let second = receipt_only(&stale, gate_words::STALE).expect("the table allows it");
    let done = commit_at(&mut g, second, times(32)).expect("the receipt lands");
    let view = g.store.snapshot();
    assert_eq!(view.seq(), seq + 1);
    let receipt = read_receipt(&view, &done.receipt.id).expect("stored");
    assert_eq!((receipt.end, receipt.word), (ReceiptEnd::Refused, Some(gate_words::STALE)));
    assert!(receipt.changed.is_empty());
    assert_eq!(view.get(&RowKey::new(NOTES_NOTE, b"a".to_vec())).and_then(|r| r.read::<String>()), Some("one".into()));
}

// ---------------------------------------------------------------------------------------------
// ST-3
// ---------------------------------------------------------------------------------------------

#[test]
fn st_3_a_wrong_marker_token_refuses_the_whole_commit() {
    let mut g = gate();
    commit_at(&mut g, plan("c11", ReceiptEnd::Applied, Batch::new().owe(WORK_NOTES, b"k".to_vec())), times(40))
        .expect("the marker is written");
    let taken = g.store.markers(&WORK_NOTES).pop().expect("one marker");
    // Written again: its token changes, so the worker that took the first one may not clear it.
    commit_at(&mut g, plan("c12", ReceiptEnd::Applied, Batch::new().owe(WORK_NOTES, b"k".to_vec())), times(41))
        .expect("rewritten");
    let seq = g.store.snapshot().seq();
    let mut old_worker = plan("c13", ReceiptEnd::Applied, Batch::new().put(note("done", "work")));
    old_worker.clear = vec![taken.clone()];
    let refusal = commit_at(&mut g, old_worker, times(42)).expect_err("the marker is no longer the one taken");
    assert_eq!(refusal.word, core_rows::store::words::MARKER_NOT_YOURS);
    assert_eq!(g.store.snapshot().seq(), seq, "nothing landed: not the row, not the receipt");
    assert!(g.store.snapshot().get(&RowKey::new(NOTES_NOTE, b"done".to_vec())).is_none());

    let current: Marker = g.store.markers(&WORK_NOTES).pop().expect("still owed");
    let mut worker = plan("c14", ReceiptEnd::Applied, Batch::new().put(note("done", "work")));
    worker.clear = vec![current];
    commit_at(&mut g, worker, times(43)).expect("the right token clears");
    assert!(g.store.markers(&WORK_NOTES).is_empty());
}

/// The door by which a constraint of the Store takes effect: the risky Setting that refuses a marker cleared with a
/// token used before is read by the Gate and handed to the Store after the commit that changes it. Switched off,
/// the clear the Store refused goes through; nothing is relaxed before the Setting says so.
#[test]
fn a_constraint_of_the_store_switched_off_by_its_setting_lets_the_write_through_from_the_next_commit_on() {
    let mut g = gate();
    let owe = |g: &mut Gate, call: &str, at: u64| commit_at(g, plan(call, ReceiptEnd::Applied, Batch::new().owe(WORK_NOTES, b"k".to_vec())), times(at)).expect("the marker is written");
    owe(&mut g, "c16", 40);
    let taken = g.store.markers(&WORK_NOTES).pop().expect("one marker");
    owe(&mut g, "c17", 41);
    let clear_with_the_old_token = |g: &mut Gate, call: &str, at: u64| {
        let mut p = plan(call, ReceiptEnd::Applied, Batch::new());
        p.clear = vec![taken.clone()];
        commit_at(g, p, times(at))
    };
    assert!(g.writer.handle.relaxed().is_none(), "every constraint is in force by default");
    assert_eq!(clear_with_the_old_token(&mut g, "c18", 42).expect_err("refused").word, core_rows::store::words::MARKER_NOT_YOURS);

    let key = core_store::KEY_REFUSE_A_TOKEN_USED_TWICE;
    let off = core_setting::set(&g.store.snapshot(), &g.tables.keys, &key, core_setting::SettingPlace::Vault, core_decls::setting::Value::Bool(false)).expect("a set");
    commit_at(&mut g, plan("c19", ReceiptEnd::Applied, off), times(43)).expect("the Setting is changed");
    assert_eq!(g.writer.handle.relaxed().keys(), vec![key], "the Store holds the one constraint relaxed, for the taint line");
    clear_with_the_old_token(&mut g, "c20", 44).expect("the clear goes through");
    assert!(g.store.markers(&WORK_NOTES).is_empty());
}

// ---------------------------------------------------------------------------------------------
// The checks of a body's batch (1b)
// ---------------------------------------------------------------------------------------------

fn verb(name: &Name) -> VerbDecl {
    g_tables().verbs.get(name).expect("declared").decl.clone()
}

fn g_tables() -> Tables {
    tables()
}

#[test]
fn a_pack_writing_another_packs_table_is_refused() {
    let t = tables();
    let other = Draft::of(RowKey::new(OTHER_THING, b"x".to_vec()), OTHER_THING, place(), &1u8);
    let refusal = check_batch(&NOTES, &verb(&NOTES_WRITE), &Batch::new().put(other), &t).expect_err("not its table");
    assert_eq!(refusal.word, gate_words::NOT_YOUR_TABLE);
    // A row of its own kind put into another table is refused too.
    let hidden = Draft::of(RowKey::new(OTHER_THING, b"x".to_vec()), NOTES_NOTE, place(), &1u8);
    let refusal = check_batch(&NOTES, &verb(&NOTES_WRITE), &Batch::new().put(hidden), &t).expect_err("wrong table");
    assert_eq!(refusal.word, gate_words::NOT_YOUR_TABLE);
    // Deleting another pack's row, and owing another pack's work.
    let refusal = check_batch(&NOTES, &verb(&NOTES_WRITE), &Batch::new().delete(RowKey::new(OTHER_THING, b"x".to_vec())), &t);
    assert_eq!(refusal.expect_err("not its table").word, gate_words::NOT_YOUR_TABLE);
    let refusal = check_batch(&NOTES, &verb(&NOTES_WRITE), &Batch::new().owe(Name::new("checkin.settled"), b"k".to_vec()), &t);
    assert_eq!(refusal.expect_err("not its work").word, gate_words::NOT_YOUR_TABLE);
    // Its own rows pass.
    let own = Batch::new().put(note("a", "x")).delete(RowKey::new(NOTES_NOTE, b"b".to_vec())).owe(WORK_NOTES, b"k".to_vec());
    check_batch(&NOTES, &verb(&NOTES_WRITE), &own, &t).expect("its own");
    // An undeclared kind is refused.
    let ghost = Draft::of(RowKey::new(Name::new("notes.ghost"), b"x".to_vec()), Name::new("notes.ghost"), place(), &1u8);
    let refusal = check_batch(&NOTES, &verb(&NOTES_WRITE), &Batch::new().put(ghost), &t).expect_err("undeclared");
    assert_eq!(refusal.word, words::KIND_NOT_DECLARED);
}

#[test]
fn a_pack_writing_grant_grant_is_refused() {
    let t = tables();
    let grant_kind = t
        .kinds
        .iter()
        .find(|k| k.what.table == core_grant::rows::TABLE_GRANT)
        .map(|k| k.name.clone())
        .expect("Grant declares a kind of grant.grant");
    let forged = Draft::of(RowKey::new(core_grant::rows::TABLE_GRANT, b"g".to_vec()), grant_kind.clone(), place(), &1u8);
    let refusal = check_batch(&NOTES, &verb(&NOTES_WRITE), &Batch::new().put(forged.clone()), &t).expect_err("a Grant");
    assert_eq!(refusal.word, gate_words::NOT_YOUR_TABLE);
    let refusal = check_batch(&NOTES, &verb(&NOTES_WRITE), &Batch::new().delete(forged.key.clone()), &t);
    assert_eq!(refusal.expect_err("a Grant").word, gate_words::NOT_YOUR_TABLE);
    // The core's own verb for it may write a Grant; no body writes a receipt.
    check_batch(&core_pack::CORE, &verb(&NOTES_WRITE), &Batch::new().put(forged), &t).expect("the core's verb");
    let receipt = Draft::of(RowKey::new(crate::kinds::TABLE_RECEIPT, b"r".to_vec()), crate::kinds::KIND_RECEIPT, place(), &1u8);
    let refusal = check_batch(&core_pack::CORE, &verb(&NOTES_WRITE), &Batch::new().put(receipt), &t).expect_err("a receipt");
    assert_eq!(refusal.word, gate_words::NOT_YOUR_TABLE);
}

/// GA21, its first half: the door classes a batch by what it does, whatever its verb declared.
#[test]
fn a_read_that_writes_is_refused() {
    let t = tables();
    let read = verb(&NOTES_READ);
    check_batch(&NOTES, &read, &Batch::new(), &t).expect("an empty batch");
    let refusal = check_batch(&NOTES, &read, &Batch::new().put(note("a", "x")), &t).expect_err("a read wrote");
    assert_eq!(refusal.word, gate_words::READ_WROTE);
    let refusal = check_batch(&NOTES, &read, &Batch::new().expect(RowKey::new(NOTES_NOTE, b"a".to_vec()), Expected::Present), &t);
    assert_eq!(refusal.expect_err("a read has no batch").word, gate_words::READ_WROTE);
}

fn memo_batch(g: &Gate, writer: Id, origin: &[u8], written_from: Vec<RowKey>) -> (RowKey, Batch) {
    let kind = g.tables.kinds.get(&NOTES_MEMO).expect("declared").clone();
    let cx = core_rows::memory::WriteContext {
        writer: core_rows::memory::Writer { id: writer, class: core_rows::memory::WriterClass::Human },
        at: Moment(50),
    };
    let new = core_rows::memory::NewRecord {
        place: place(),
        text: "remember the milk".into(),
        fields: Default::default(),
        source: core_rows::memory::Source::UserStated,
        level: 0,
        written_from,
        origin: origin.to_vec(),
    };
    let (record, batch) = core_memory::put_record(&g.store.snapshot(), &kind, &cx, new).expect("Memory's move");
    (core_rows::memory::record_key(record), batch)
}

#[test]
fn a_pack_writes_its_own_kinds_in_memorys_tables_through_memorys_moves() {
    let mut g = gate();
    // A source record first, so that Memory's move joins a lineage row beside the second.
    let (source, first) = memo_batch(&g, person("ada").id, b"memo-0", Vec::new());
    check_batch(&NOTES, &verb(&NOTES_WRITE), &first, &g.tables).expect("its own record and its index entries");
    commit_at(&mut g, plan("c20", ReceiptEnd::Applied, first), times(49)).expect("lands");
    let (_, batch) = memo_batch(&g, person("ada").id, b"memo-1", vec![source]);
    assert!(batch.wants.iter().any(|w| matches!(w, Want::Put(d) if d.kind == core_rows::memory::KIND_LINEAGE)));
    check_batch(&NOTES, &verb(&NOTES_WRITE), &batch, &g.tables).expect("its own record, its lineage, its index entries");
    // The other pack may not write that record or its side rows.
    let refusal = check_batch(&OTHER, &verb(&NOTES_WRITE), &batch, &g.tables).expect_err("not its kind");
    assert_eq!(refusal.word, gate_words::NOT_YOUR_TABLE);
    // A lineage row alone, hung from no row of its own in the batch, is refused.
    let lineage_only = Batch {
        expects: Vec::new(),
        uses: Vec::new(),
        wants: batch
            .wants
            .iter()
            .filter(|w| matches!(w, Want::Put(d) if d.kind == core_rows::memory::KIND_LINEAGE))
            .cloned()
            .collect(),
    };
    let refusal = check_batch(&NOTES, &verb(&NOTES_WRITE), &lineage_only, &g.tables).expect_err("no own row");
    assert_eq!(refusal.word, gate_words::NOT_YOUR_TABLE);
    // And it lands, stamped by the actor it names.
    commit_at(&mut g, plan("c21", ReceiptEnd::Applied, batch), times(50)).expect("lands");
}

/// GA13, its first part: an overwrite is checked against the row the store holds before the commit (the writer
/// the original row names), not against what the batch says of itself.
#[test]
fn memory_1_a_row_naming_another_writer_than_the_actor_is_refused() {
    let mut g = gate();
    let (_, batch) = memo_batch(&g, person("mallory").id, b"memo-2", Vec::new());
    let refusal = commit_at(&mut g, plan("c22", ReceiptEnd::Applied, batch), times(51)).expect_err("another writer");
    assert_eq!(refusal.word, words::WRITER_MISMATCH);
    assert_eq!(g.store.snapshot().seq(), 0);
}

// ---------------------------------------------------------------------------------------------
// The clock, the hook
// ---------------------------------------------------------------------------------------------

struct FixedClock(u64);
impl Clock for FixedClock {
    fn now(&self) -> Times {
        times(self.0)
    }
}

#[test]
fn the_stamp_is_read_from_the_clock_port_inside_the_commit() {
    let mut g = gate();
    let refusal = commit(&mut g, plan("c30", ReceiptEnd::Applied, Batch::new())).expect_err("no clock");
    assert_eq!(refusal.word, words::NO_CLOCK);
    g.ports.clock = Some(Arc::new(FixedClock(777)));
    let done = commit(&mut g, plan("c30", ReceiptEnd::Applied, Batch::new().put(note("a", "x")))).expect("lands");
    assert_eq!(done.receipt.at, Moment(777));
    let row = g.store.snapshot().get(&RowKey::new(NOTES_NOTE, b"a".to_vec())).expect("there");
    assert_eq!(row.stamp.when, Moment(777));
}

#[test]
fn sg_4_a_changed_key_with_a_hook_arms_its_job_again_in_the_same_commit() {
    let mut g = gate();
    // The first commit's rows of Setting, and the job armed from the default.
    let keys = &g.tables.keys;
    let first = core_setting::first_commit(keys);
    let job = g.tables.jobs.get(&JOB).expect("declared").clone();
    let in_force: core_schedule::InForce = [(CADENCE, every(60_000))].into_iter().collect();
    let arming = core_schedule::Arming { now: Moment(100), place: place(), this_copy: id("copy"), armed_by: None };
    let armed = core_schedule::arm(&g.store.snapshot(), &job, None, None, &in_force, &arming).expect("armed");
    let mut p = plan("c40", ReceiptEnd::FirstCommit, first.and(armed));
    p.header.verb = Name::new("gate.first_commit");
    commit_at(&mut g, p, times(100)).expect("the first commit");

    // A batch with no Setting value owes nothing.
    assert!(hook_rows(&g.store.snapshot(), &g.tables, &Batch::new().put(note("a", "x")), Moment(200)).expect("ok").is_empty());

    let set = core_setting::set(&g.store.snapshot(), &g.tables.keys, &CADENCE, core_setting::SettingPlace::Vault, every(5_000))
        .expect("a set");
    let owed = hook_rows(&g.store.snapshot(), &g.tables, &set, Moment(200)).expect("the hook");
    assert!(!owed.is_empty(), "the job's due row is armed again");
    let done = commit_at(&mut g, plan("c41", ReceiptEnd::Applied, set), times(200)).expect("lands");
    let due_key = core_schedule::DueKey::new(JOB, None).row_key();
    assert!(done.receipt.changed.contains(&due_key), "the due row changed in the commit of the change");
    let due = g.store.snapshot().get(&due_key).and_then(|r| core_schedule::DueRow::from_row(&r)).expect("the due row");
    assert_eq!(due.trigger(), &core_decls::schedule::Trigger::Every { period_ms: 5_000, first: None });
}

#[test]
fn set_kinds_keeps_the_folded_state_current() {
    let mut g = gate();
    let kinds = g.tables.kinds.clone();
    let committed = set_kinds(&mut g, &kinds).expect("the table of kinds");
    assert_eq!(g.folded.store_seq, committed.seq);
    commit_at(&mut g, plan("c50", ReceiptEnd::Applied, Batch::new().put(note("a", "x"))), times(60)).expect("lands");
}

#[test]
fn the_stores_other_writes_go_through_the_one_handle() {
    let mut g = gate();
    g.ports.clock = Some(Arc::new(FixedClock(900)));
    let hash = stage_blob(&mut g, b"large bytes").expect("staged");
    let mut with_blob = plan("c60", ReceiptEnd::Applied, Batch::new().put(note("file", "uses the blob")));
    with_blob.arrived = vec![Op::UseBlob { hash }];
    let req = request("c60", b"input");
    let done = commit_call(&mut g, with_blob, request_digest(&req, &person("ada"))).expect("lands");
    assert_eq!(g.store.blob_uses(&hash), 1);
    assert_eq!(done.receipt.changed.len(), 2, "the row and the key of the call; a blob's use is no key");
    assert_eq!(prune_feed(&mut g, Moment(901), 0).expect("pruned"), done.committed.seq, "no reader holds the feed");
    assert!(compact_when_larger(&mut g, 0).expect("compacted").is_some());
    assert_eq!(g.folded.store_seq, g.store.snapshot().seq(), "neither moved the commit number");
}

// ---------------------------------------------------------------------------------------------
// J3: chains of signed acts in one plan (g5-1, g6-14, NOTES-G6-CALL's finding); Memory's erase
// ---------------------------------------------------------------------------------------------

/// A vault of start A through `Gate::open`; the owner's key is the key it signs with.
fn rooted() -> Gate {
    crate::open::OpenArgs::new(crate::open::StoreAt::InMemory, core_secret::Keystore::in_memory(), times(1))
        .start(crate::open::Start::OwnersKey)
        .open()
        .unwrap_or_else(|r| panic!("start A opens: {r}"))
}

/// The drafts signed by the owner's key as one chain after the log's heads, each the child of the one before.
fn chain(g: &Gate, drafts: Vec<(Name, Vec<u8>)>, at: u64) -> Vec<core_vault::SignedAct> {
    let key = g.signing_key.expect("start A keeps the owner's key");
    let public = g.keystore.public(&key).expect("kept");
    let vault = g.folded.vault.vault().expect("rooted");
    let view = g.store.snapshot();
    let mut seq = core_vault::log::signer_seq(&view, &public).map_or(0, |s| s.last);
    let mut parents = core_vault::log::heads(&view);
    parents.sort();
    let mut out = Vec::new();
    for (kind, payload) in drafts {
        seq += 1;
        let body = core_vault::ActBody { vault: Some(vault), kind, payload, signer: public, seq, parents, at: Moment(at), actor: None };
        let act = core_vault::SignedAct::sign(body, &g.keystore, &key).expect("signed");
        parents = vec![act.id()];
        out.push(act);
    }
    out
}

fn owner_plan(g: &Gate, call: &str, acts: Vec<core_vault::SignedAct>) -> CommitPlan {
    let who = Holder::person(g.folded.people.first_person().expect("the first person"));
    let mut p = plan(call, ReceiptEnd::Applied, Batch::new());
    p.header.actor = who;
    p.header.for_whom = who;
    p.header.under = Vec::new();
    p.header.place = core_vault::log::log_place();
    p.acts = acts;
    p
}

fn admit(p: core_people::PersonId) -> (Name, Vec<u8>) {
    let a = core_people::acts::Admitted { person: p, kind: core_people::PersonKind::Human, invitation: None, rooting: false, first: false };
    (core_people::acts::KIND_PERSON_ADMITTED, postcard::to_allocvec(&a).expect("encodes"))
}

fn give_read(holder: Holder) -> (Name, Vec<u8>) {
    let g = core_grant::fold::Give {
        holder,
        role: None,
        powers: [core_decls::grant::powers::READ].into(),
        reach: core_grant::Reach::Vault,
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    (core_grant::fold::act_kinds::GIVE, core_grant::fold::payload(&g))
}

/// A chain made in one plan counts whole. GA2 at its end: inside the committing write the door looks the Grants of
/// the act up again in the folded state, and a write under a Grant that has ended is refused with nothing landed.
#[test]
fn a_chain_of_three_dependent_acts_in_one_plan_all_count_and_the_receipt_lists_them() {
    let mut g = rooted();
    let p2 = core_people::PersonId::of(&[b"second"]);
    // Each act needs the one before it: the give names a person only the admission makes in, the
    // take-back a Grant only the give makes.
    let first_two = chain(&g, vec![admit(p2), give_read(Holder::person(p2))], 50);
    let given = core_grant::GrantId::of(&[&first_two[1].id().0.to_stored()]);
    let take_back = (core_grant::fold::act_kinds::TAKE_BACK, core_grant::fold::payload(&core_grant::fold::TakeBack { grant: given }));
    let mut acts = first_two.clone();
    let third = {
        let key = g.signing_key.expect("the owner's key");
        let public = g.keystore.public(&key).expect("kept");
        let body = core_vault::ActBody {
            vault: g.folded.vault.vault(),
            kind: take_back.0,
            payload: take_back.1,
            signer: public,
            seq: first_two[1].body.seq + 1,
            parents: vec![first_two[1].id()],
            at: Moment(50),
            actor: None,
        };
        core_vault::SignedAct::sign(body, &g.keystore, &key).expect("signed")
    };
    acts.push(third);
    let seq = g.seq();
    let p = owner_plan(&g, "chain", acts.clone());
    let done = commit_at(&mut g, p, times(50)).unwrap_or_else(|r| panic!("the chain lands: {r}"));
    assert_eq!(g.seq(), seq + 1, "one commit");
    assert_eq!(done.receipt.acts, acts.iter().map(|a| a.id()).collect::<Vec<_>>(), "the receipt lists the three acts appended");
    let view = g.store.snapshot();
    // An end that counts is recorded as proved (card T2): the take-back alone. The admission and the give are counted.
    let verdicts: Vec<_> = acts.iter().map(|act| core_vault::log::verdict(&view, &act.id())).collect();
    assert!(matches!(verdicts[..], [Some(core_vault::Verdict::Counted), Some(core_vault::Verdict::Counted), Some(core_vault::Verdict::Proved)]), "{verdicts:?}");
    assert!(g.folded.people.is_in(&p2), "the admission counts");
    assert_eq!(g.folded.grant.grant(&given).map(|(_, s)| s), Some(core_grant::GrantState::Ended), "the give counted, then its take-back");
    assert_eq!(g.folded.store_seq, g.seq());

    // GA2: a write that runs under the Grant just taken back is refused at the door, and nothing of it lands.
    let mut late = plan("late", ReceiptEnd::Applied, Batch::new().put(note("late", "under an ended Grant")));
    late.header.under = vec![given.0];
    let seq = g.seq();
    let refusal = commit_at(&mut g, late, times(51)).expect_err("the Grant has ended");
    assert_eq!(refusal.word, gate_words::POWER_ENDED);
    assert_eq!(g.seq(), seq, "nothing landed");
}

/// GA14 at the commit door: a refusal comes back as the typed word of the rule that gave it, unchanged, and is
/// told apart from a stale store (`gate.stale`) and from the Store's own refusals.
#[test]
fn a_plan_whose_second_act_the_fold_refuses_lands_nothing_with_the_rules_word() {
    let mut g = rooted();
    let p2 = core_people::PersonId::of(&[b"second"]);
    let stranger = core_people::PersonId::of(&[b"never admitted"]);
    let acts = chain(&g, vec![admit(p2), give_read(Holder::person(stranger))], 60);
    let (seq, folded_seq) = (g.seq(), g.folded.store_seq);
    let mut p = owner_plan(&g, "refused chain", acts.clone());
    p.batch = Batch::new().put(note("a", "beside the acts"));
    let refusal = commit_at(&mut g, p, times(60)).expect_err("the second act counts for nothing");
    assert_eq!(refusal.word, crate::fold::HOLDER_NOT_IN, "the rule's own word: {refusal}");
    let view = g.store.snapshot();
    assert_eq!(g.seq(), seq, "nothing landed: not the first act, not the row, not a receipt");
    assert!(!core_vault::log::in_log(&view, &acts[0].id()) && !core_vault::log::in_log(&view, &acts[1].id()));
    assert!(view.get(&RowKey::new(NOTES_NOTE, b"a".to_vec())).is_none());
    assert_eq!(g.folded.store_seq, folded_seq);
    assert!(!g.folded.people.is_in(&p2), "the live folded state did not move");
}

#[test]
fn memorys_own_erase_lands_through_the_door_and_an_emptied_body_without_its_mark_does_not() {
    let mut g = gate();
    let (memo, put) = memo_batch(&g, person("ada").id, b"memo-erase", Vec::new());
    commit_at(&mut g, plan("put memo", ReceiptEnd::Applied, put), times(50)).expect("the record lands");
    // A body emptied with no erase begun: no statement of anyone, and no erase either.
    let row = g.store.snapshot().get(&memo).expect("the record");
    let emptied = Batch::new()
        .expect(memo.clone(), Expected::Version(row.version()))
        .put(Draft { key: memo.clone(), kind: row.kind.clone(), place: row.place, body: Vec::new(), readers: None });
    let refusal = commit_at(&mut g, plan("empty it", ReceiptEnd::Applied, emptied), times(51)).expect_err("no erase begun");
    assert_eq!(refusal.word, words::WRITER_MISMATCH);
    // `memory.erase`'s batch (Memory's `erase_begin`, the verb's body answers it as it is): the
    // emptied body under the erase's mark passes the writer check (gate-g7r-15 mended).
    let cx = core_rows::memory::WriteContext { writer: core_rows::memory::Writer { id: person("ada").id, class: core_rows::memory::WriterClass::Human }, at: Moment(52) };
    let (_, first) = core_memory::erase_begin(&g.store.snapshot(), &cx, &memo).expect("the erase begins");
    commit_at(&mut g, plan("erase", ReceiptEnd::Applied, first), times(52)).unwrap_or_else(|r| panic!("the erase's first commit lands: {r}"));
    assert!(g.store.snapshot().get(&memo).is_some_and(|r| r.body.is_empty()), "the body is emptied");
    assert!(matches!(core_memory::mark_of(&g.store.snapshot(), &memo), Some(core_memory::Mark::Erased { .. })));
    let second = core_memory::purge(&g.store.snapshot(), &cx, &memo).expect("the purge");
    commit_at(&mut g, plan("purge", ReceiptEnd::Applied, second), times(53)).expect("the purge lands");
    assert!(g.store.snapshot().get(&memo).is_none(), "the row is gone");
}

// ---------------------------------------------------------------------------------------------
// Card T21: a receipt is a head and lines
// ---------------------------------------------------------------------------------------------

/// A view that gives the rows of one place and no other: what a reader whose Grant reaches that place is given.
struct OnlyAt<'a>(&'a dyn View, Place);

impl View for OnlyAt<'_> {
    fn get(&self, key: &RowKey) -> Option<core_rows::store::Row> {
        self.0.get(key).filter(|row| row.place == self.1)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, core_rows::store::Row)> {
        self.0.scan(table, prefix).into_iter().filter(|(_, row)| row.place == self.1).collect()
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

/// Card T21, "a receipt is a head and lines" (GA22: a receipt stays in the compartment of what it names): one
/// act writes a row at its own place and a row in another world. The head is one row at the act's place and
/// names no changed row; each changed row has one line, a row at that row's own place, with the row's key and
/// kind and none of its content. Read through the whole store the receipt names every row; read by a reader of
/// the act's place it names the rows of that place, and nothing it is given counts the line it is not given.
#[test]
fn t21_a_receipt_is_stored_as_a_head_at_the_acts_place_and_one_line_at_the_place_of_each_changed_row() {
    let mut g = gate();
    let cellar = Place::whole_world(id("another world"));
    let (here, there) = (RowKey::new(NOTES_NOTE, b"here".to_vec()), RowKey::new(NOTES_NOTE, b"there".to_vec()));
    let hidden = Draft::of(there.clone(), NOTES_NOTE, cellar, &"kept in the cellar".to_string());
    let done = commit_at(&mut g, plan("t21", ReceiptEnd::Applied, Batch::new().put(note("here", "seen")).put(hidden)), times(10)).expect("the act lands");
    assert_eq!(done.receipt.changed, vec![here.clone(), there.clone()], "the receipt handed back names both rows");
    let view = g.store.snapshot();

    let head: Receipt = view.get(&receipt_key(&done.receipt.id)).expect("the head").read_in_form().expect("a head reads as a receipt");
    assert!(head.changed.is_empty(), "the head names no changed row");
    let lines: Vec<(Place, ReceiptLine)> =
        view.scan(&crate::kinds::TABLE_RECEIPT_LINE, b"").into_iter().map(|(_, row)| (row.place, row.read().expect("a line reads"))).collect();
    let mut named: Vec<(Place, RowKey, Name)> = lines.iter().map(|(place, line)| (*place, line.key.clone(), line.kind.clone())).collect();
    named.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(named, vec![(place(), here.clone(), NOTES_NOTE), (cellar, there, NOTES_NOTE)], "one line for each row, at the row's place");
    assert!(lines.iter().all(|(_, line)| line.receipt == done.receipt.id));
    for (_, row) in view.scan(&crate::kinds::TABLE_RECEIPT_LINE, b"") {
        assert!(!row.body.windows(4).any(|w| w == b"seen" || w == b"kept"), "a line holds no content");
    }
    assert!(view.scan(&crate::kinds::TABLE_RECEIPT_LINE_HERE, b"").is_empty(), "the rows travel, so their lines do");

    assert_eq!(read_receipt(&view, &done.receipt.id), Some(done.receipt.clone()), "the whole store gives every line");
    let reader = OnlyAt(&view, place());
    let shown = read_receipt(&reader, &done.receipt.id).expect("the reader of the act's place is shown the head");
    assert_eq!(shown.changed, vec![here], "and the line of the row it may read; the other is neither shown nor counted");
    assert_eq!(Receipt { changed: Vec::new(), ..shown }, head, "the head is the same for every reader");
    assert_eq!(read_receipt(&OnlyAt(&view, cellar), &done.receipt.id), None, "a reader who may not read the act's place is shown no head");
}

/// Card T21: a line stays on this machine where the row it names does. The key of a call is a row of a kind
/// declared to stay on one machine; its line is of the kind that stays, and the line of the note travels.
#[test]
fn t21_the_line_of_a_row_that_stays_on_one_machine_stays_with_it() {
    let mut g = gate();
    let req = request("t21-call", b"in");
    let p = CommitPlan { header: header("t21-call", NOTES_WRITE), ..plan("t21-call", ReceiptEnd::Applied, Batch::new().put(note("a", "first"))) };
    commit_call_at(&mut g, p, times(10), request_digest(&req, &person("ada"))).expect("the call lands");
    let view = g.store.snapshot();
    let tables_named = |table: &Name| view.scan(table, b"").into_iter().filter_map(|(_, row)| row.read::<ReceiptLine>()).map(|line| line.key.table).collect::<Vec<_>>();
    assert_eq!(tables_named(&crate::kinds::TABLE_RECEIPT_LINE), vec![NOTES_NOTE]);
    assert_eq!(tables_named(&crate::kinds::TABLE_RECEIPT_LINE_HERE), vec![TABLE_CALL]);
}

/// Card T21, "the lines of a receipt sit at the place of the row each names", for the act's own caller: an act
/// changed a row at its own place and a row in a world its caller's reach does not hold. The receipt the caller is
/// handed names the first row and not the second, at the first answer and at a repeat of the same request (read
/// again through the key of the call); the Owner is handed both. GA22: a receipt stays in the compartment of what
/// it names. GA10, the receipt's half: a first and a repeated answer's receipt is shown under its reader's reach,
/// and the head (the effect it reports) is the same whatever lines are withheld.
#[test]
fn t21_a_caller_is_handed_a_receipt_that_names_no_row_outside_its_reach_at_the_first_answer_and_at_the_repeat() {
    use crate::view::Reader;
    use core_rows::scope::{ScopeValue, Sight, Window};
    let mut g = gate();
    let cellar = Place::whole_world(id("another world"));
    let (here, there) = (RowKey::new(NOTES_NOTE, b"here".to_vec()), RowKey::new(NOTES_NOTE, b"there".to_vec()));
    let hidden = Draft::of(there.clone(), NOTES_NOTE, cellar, &"kept in the cellar".to_string());
    let req = request("t21-reach", b"in");
    let p = CommitPlan { header: header("t21-reach", NOTES_WRITE), ..plan("t21-reach", ReceiptEnd::Applied, Batch::new().put(note("here", "seen")).put(hidden)) };
    let call = p.header.call;
    let done = commit_call_at(&mut g, p, times(10), request_digest(&req, &person("ada"))).expect("the call lands");
    assert!(done.receipt.changed.contains(&there), "the Gate's own receipt of the commit names every row");

    let ada = Reader::Value(ScopeValue { reader: person("ada").id, at: Moment(10), sights: vec![Sight { place: place(), window: Window::ALWAYS, floor: 0 }] });
    let first = receipt_for_caller(&g, &done, &ada);
    assert!(first.changed.contains(&here), "the row inside the caller's reach is named: {:?}", first.changed);
    assert!(!first.changed.contains(&there), "the first answer does not name the row outside it");
    assert!(first.changed.iter().all(|key| g.store.snapshot().get(key).is_some_and(|row| row.place == place())), "every line handed over sits inside the reach");
    assert_eq!(Receipt { changed: Vec::new(), ..first.clone() }, Receipt { changed: Vec::new(), ..done.receipt.clone() }, "the head is the act's own");

    // The repeat: the key of the call names the receipt, and it is read again as the same reader may see it.
    let view = g.store.snapshot();
    let kept = find_call(&view, &call).expect("the key of the call");
    assert_eq!(receipt_as_seen(&view, &kept.receipt, &ada), Some(first), "the repeat hands the same receipt, the hidden row unnamed");

    let nobody = Reader::Value(ScopeValue::nothing(id("a stranger"), Moment(10)));
    assert!(receipt_as_seen(&view, &kept.receipt, &nobody).expect("the head").changed.is_empty(), "a reach that holds no place is handed no line");
    let owner = Reader::Everything { reader: person("ada").id, at: Moment(10) };
    let whole = receipt_as_seen(&view, &kept.receipt, &owner).expect("the head");
    assert_eq!(whole.changed, done.receipt.changed, "the Owner is handed every line");
}
