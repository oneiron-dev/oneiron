use super::*;
use crate::folded::Folded;
use crate::kinds::{KIND_CALL, TABLE_CALL};
use crate::types::{CallId, CallReq, Clock, Ports};
use crate::view::{BodyOf, NarrowedView, Reader};
use core_rows::scope::{ScopeValue, Sight, Window};
pub(super) use crate::call::tests::at as times;
use crate::verbs::VerbTable;
use crate::words as gate_words;
use core_base::fingerprint::Purpose;
use core_decls::grant::Holder;
use core_pack_api::{BodyForm, Declaration, EffectDecl, VerbDecl, Version};
use core_pack::Tables;
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, Shape, View, Want};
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
    Holder::person(id(text))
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

pub(super) fn host_plan(call: CallId, verb: Name, actor: Holder, place: Place, batch: Batch) -> CommitPlan {
    let mut plan = crate::open::plan_of(call, verb, actor, Origin::Host, ReceiptEnd::Applied, batch);
    plan.header.place = place;
    plan
}

pub(super) fn plan(call: &str, end: ReceiptEnd, batch: Batch) -> CommitPlan {
    let mut plan = host_plan(CallId(id(call)), NOTES_WRITE, person("ada"), place(), batch);
    plan.header.under.push(id("grant"));
    plan.end = end;
    plan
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

#[test]
fn ga_1_a_landed_act_has_its_receipt_in_the_same_commit() {
    let mut g = gate();
    let done = commit_at(&mut g, plan("c1", ReceiptEnd::Applied, Batch::new().put(note("a", "first"))), times(10))
        .expect("the act lands");
    let view = g.store.snapshot();
    assert_eq!(view.seq(), done.committed.seq, "one commit");
    let row = view.get(&RowKey::new(NOTES_NOTE, b"a")).expect("the row is there");
    let receipt = read_receipt(&view, &done.receipt.id).expect("the receipt is there at the same seq");
    assert_eq!(receipt, done.receipt);
    assert_eq!(row.stamp.basis, receipt.id.0, "the row's basis is its receipt");
    assert_eq!(row.stamp.who, person("ada").id);
    assert_eq!(row.stamp.when, Moment(10));
    assert_eq!(row.stamp.machine, id("machine"));
    assert_eq!(receipt.changed, vec![RowKey::new(NOTES_NOTE, b"a")], "keys, never content");
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    let raw = view.get(&receipt_key(&receipt.id)).expect("a receipt row");
    assert!(!raw.body.windows(5).any(|w| w == b"first"));
    assert_eq!(g.folded.store_seq, done.committed.seq);
    assert_eq!(g.writer.last_proof().map(|p| p.seq()), Some(done.committed.seq));
}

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
fn ga_3_the_key_of_a_call_and_its_three_cases() {
    let mut g = gate();
    let actor = person("ada");
    let req = request("c5", b"input");
    let digest = request_digest(&req, &actor);
    let mut first = plan("c5", ReceiptEnd::Applied, Batch::new().put(note("a", "x")));
    first.keep_answer = Some(b"answer".to_vec());
    let done = commit_call_at(&mut g, first, times(20), digest).expect("lands");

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

    let other = request("c5", b"other input");
    assert!(!same_request(&kept, &other, &actor));
    assert!(!same_request(&kept, &req, &person("bob")), "another actor is another request");
    let reused = commit_call_at(&mut g, plan("c5", ReceiptEnd::Held, Batch::new()), times(22), request_digest(&other, &actor));
    assert_eq!(reused.expect_err("reused").word, gate_words::CALL_ID_REUSED);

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
        Batch::new().expect(RowKey::new(NOTES_NOTE, b"a"), Expected::Absent).put(note("a", "two")),
    );
    let refusal = commit_at(&mut g, stale.clone(), times(31)).expect_err("stale");
    assert_eq!(refusal.word, gate_words::STALE);
    let view = g.store.snapshot();
    assert_eq!(view.seq(), seq, "nothing landed");
    assert_eq!(g.folded.store_seq, folded_before, "nothing of the Gate's state moved");
    assert_eq!(g.writer.last_proof().map(|p| p.seq()), Some(seq));
    assert_eq!(view.get(&RowKey::new(NOTES_NOTE, b"a")).and_then(|r| r.read::<String>()), Some("one".into()));

    // The stale refusal's receipt is a second, small commit with nothing of the batch.
    let second = receipt_only(&stale, gate_words::STALE).expect("the table allows it");
    let done = commit_at(&mut g, second, times(32)).expect("the receipt lands");
    let view = g.store.snapshot();
    assert_eq!(view.seq(), seq + 1);
    let receipt = read_receipt(&view, &done.receipt.id).expect("stored");
    assert_eq!((receipt.end, receipt.word), (ReceiptEnd::Refused, Some(gate_words::STALE)));
    assert!(receipt.changed.is_empty());
    assert_eq!(view.get(&RowKey::new(NOTES_NOTE, b"a")).and_then(|r| r.read::<String>()), Some("one".into()));
}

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

#[test]
fn a_pack_writing_another_packs_table_is_refused() {
    let t = tables();
    let write = &t.verbs.get(&NOTES_WRITE).unwrap().decl;
    let check = |batch: Batch| check_batch(&NOTES, write, &batch, &t);
    let foreign = RowKey::new(OTHER_THING, b"x");
    for batch in [
        Batch::new().put(Draft::of(foreign.clone(), OTHER_THING, place(), &1u8)),
        Batch::new().put(Draft::of(foreign.clone(), NOTES_NOTE, place(), &1u8)),
        Batch::new().delete(foreign),
        Batch::new().owe(Name::new("checkin.settled"), b"k".to_vec()),
    ] {
        assert_eq!(check(batch).unwrap_err().word, gate_words::NOT_YOUR_TABLE);
    }
    let own = Batch::new().put(note("a", "x")).delete(RowKey::new(NOTES_NOTE, b"b")).owe(WORK_NOTES, b"k".to_vec());
    check(own).unwrap();
    let name = Name::new("notes.ghost");
    let ghost = Draft::of(RowKey::new(name.clone(), b"x"), name, place(), &1u8);
    assert_eq!(check(Batch::new().put(ghost)).unwrap_err().word, words::KIND_NOT_DECLARED);
}

#[test]
fn a_read_that_writes_is_refused() {
    let t = tables();
    let read = &t.verbs.get(&NOTES_READ).unwrap().decl;
    check_batch(&NOTES, read, &Batch::new(), &t).unwrap();
    let key = RowKey::new(NOTES_NOTE, b"a");
    for batch in [
        Batch::new().put(note("a", "x")),
        Batch::new().expect(key.clone(), Expected::Present),
        Batch::new().use_blob(key, core_rows::store::BlobHash::of(b"bytes")),
        Batch::new().owe(WORK_NOTES, b"k".to_vec()),
    ] {
        assert_eq!(check_batch(&NOTES, read, &batch, &t).unwrap_err().word, gate_words::READ_WROTE);
    }
}

#[test]
fn a_pack_writing_grant_grant_is_refused() {
    use core_grant::rows::{KIND_GRANT, TABLE_GRANT};
    let t = tables();
    let write = &t.verbs.get(&NOTES_WRITE).unwrap().decl;
    let key = RowKey::new(TABLE_GRANT, b"g");
    let grant = Draft::of(key.clone(), KIND_GRANT, place(), &1u8);
    for batch in [Batch::new().put(grant.clone()), Batch::new().delete(key)] {
        assert_eq!(check_batch(&NOTES, write, &batch, &t).unwrap_err().word, gate_words::NOT_YOUR_TABLE);
    }
    check_batch(&core_pack::CORE, write, &Batch::new().put(grant), &t).unwrap();
    let receipt = Draft::of(RowKey::new(crate::kinds::TABLE_RECEIPT, b"r"), crate::kinds::KIND_RECEIPT, place(), &1u8);
    let refused = check_batch(&core_pack::CORE, write, &Batch::new().put(receipt), &t).unwrap_err();
    assert_eq!(refused.word, gate_words::NOT_YOUR_TABLE);
}

fn memo_batch(g: &Gate, writer: Id, origin: &[u8], written_from: Vec<RowKey>) -> (RowKey, Batch) {
    let kind = g.tables.kinds.get(&NOTES_MEMO).expect("declared");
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
        occurred: None,
    };
    let (record, batch) = core_memory::put_record(&g.store.snapshot(), kind, &cx, new).expect("Memory's move");
    (core_rows::memory::record_key(record), batch)
}

#[test]
fn a_pack_writes_its_own_kinds_in_memorys_tables_through_memorys_moves() {
    let mut g = gate();
    let write = g.tables.verbs.get(&NOTES_WRITE).unwrap().decl.clone();
    // A source record first, so that Memory's move joins a lineage row beside the second.
    let (source, first) = memo_batch(&g, person("ada").id, b"memo-0", Vec::new());
    check_batch(&NOTES, &write, &first, &g.tables).expect("its own record and its index entries");
    commit_at(&mut g, plan("c20", ReceiptEnd::Applied, first), times(49)).expect("lands");
    let (_, batch) = memo_batch(&g, person("ada").id, b"memo-1", vec![source]);
    assert!(batch.wants.iter().any(|w| matches!(w, Want::Put(d) if d.kind == core_rows::memory::KIND_LINEAGE)));
    check_batch(&NOTES, &write, &batch, &g.tables).expect("its own record, its lineage, its index entries");
    // The other pack may not write that record or its side rows.
    let refusal = check_batch(&OTHER, &write, &batch, &g.tables).expect_err("not its kind");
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
    let refusal = check_batch(&NOTES, &write, &lineage_only, &g.tables).expect_err("no own row");
    assert_eq!(refusal.word, gate_words::NOT_YOUR_TABLE);
    // And it lands, stamped by the actor it names.
    commit_at(&mut g, plan("c21", ReceiptEnd::Applied, batch), times(50)).expect("lands");
}

// Guards against a pack rewriting another person's Memory row under a forged writer.
#[test]
fn a_row_naming_another_writer_than_the_actor_is_refused() {
    let mut g = gate();
    let (_, batch) = memo_batch(&g, person("mallory").id, b"memo-2", Vec::new());
    let refusal = commit_at(&mut g, plan("c22", ReceiptEnd::Applied, batch), times(51)).expect_err("another writer");
    assert_eq!(refusal.word, words::WRITER_MISMATCH);
    assert_eq!(g.store.snapshot().seq(), 0);
}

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
    let row = g.store.snapshot().get(&RowKey::new(NOTES_NOTE, b"a")).expect("there");
    assert_eq!(row.stamp.when, Moment(777));
}

#[test]
fn the_stores_other_writes_go_through_the_one_handle() {
    let mut g = gate();
    let hash = stage_blob(&mut g, b"large bytes").expect("staged");
    let mut with_blob = plan("c60", ReceiptEnd::Applied, Batch::new().put(note("file", "uses the blob")));
    with_blob.arrived = vec![Op::UseBlob { hash }];
    let req = request("c60", b"input");
    let digest = request_digest(&req, &person("ada"));
    let done = commit_call_at(&mut g, with_blob, times(900), digest).expect("lands");
    assert_eq!(g.store.blob_uses(&hash), 1);
    assert_eq!(done.receipt.changed.len(), 2, "the row and the key of the call; a blob's use is no key");
    assert_eq!(prune_feed(&mut g, Moment(901), 0).expect("pruned"), done.committed.seq, "no reader holds the feed");
    assert!(compact_when_larger(&mut g, 0).expect("compacted").is_some());
    assert_eq!(g.folded.store_seq, g.store.snapshot().seq(), "neither moved the commit number");
}

pub(super) fn chain(g: &Gate, drafts: Vec<(Name, Vec<u8>)>, at: u64) -> Vec<core_vault::SignedAct> {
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

pub(super) fn admit(p: core_people::PersonId) -> (Name, Vec<u8>) {
    let a = core_people::acts::Admitted { person: p, kind: core_people::PersonKind::Human, invitation: None, rooting: false, first: false };
    (core_people::acts::KIND_PERSON_ADMITTED, postcard::to_allocvec(&a).expect("encodes"))
}

// A take-back folded in the same plan ends the Grant its write runs under, so the write is refused and nothing lands.
#[test]
fn a_write_under_a_grant_ended_in_the_same_plan_is_refused_with_nothing_landed() {
    let mut args = crate::call::tests::rooted::open_args(vec![], vec![]);
    args.times = times(1);
    let mut g = Gate::open(args).unwrap();
    let p2 = core_people::PersonId::of(&[b"second"]);
    let give = core_grant::fold::Give::new(
        Holder::person(p2), None, [core_decls::grant::powers::READ].into(),
        core_grant::Reach::Vault, core_grant::GrantKind::Ordinary,
    );
    let give_draft = (core_grant::fold::act_kinds::GIVE, core_grant::fold::payload(&give));
    let acts = chain(&g, vec![admit(p2), give_draft], 50);
    let given = core_grant::GrantId::of(&[&acts[1].id().0.to_stored()]);
    let who = Holder::person(g.folded.people.first_person().expect("the first person"));
    let mut first = host_plan(CallId(id("give")), NOTES_WRITE, who, crate::open::vault_place(), Batch::new());
    first.acts = acts;
    commit_at(&mut g, first, times(50)).expect("the admission and the give land");
    assert_eq!(g.folded.grant.grant(&given).unwrap().1, core_grant::GrantState::Standing);

    let take_back = (
        core_grant::fold::act_kinds::TAKE_BACK,
        core_grant::fold::payload(&core_grant::fold::TakeBack { grant: given }),
    );
    let mut late = plan("late", ReceiptEnd::Applied, Batch::new().put(note("late", "under an ended Grant")));
    late.header.under = vec![given.0];
    late.acts = chain(&g, vec![take_back], 51);
    let seq = g.store.snapshot().seq();
    let refusal = commit_at(&mut g, late, times(51))
        .expect_err("a take-back folded in this plan ends the Grant the write runs under");
    assert_eq!(refusal.word, gate_words::POWER_ENDED);
    assert_eq!(g.store.snapshot().seq(), seq, "nothing landed");
    assert!(
        g.store.snapshot().get(&RowKey::new(NOTES_NOTE, b"late".to_vec())).is_none(),
        "the write under the ended Grant did not land"
    );
    assert_eq!(g.folded.grant.grant(&given).unwrap().1, core_grant::GrantState::Standing);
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

fn two_places() -> (Batch, RowKey, RowKey, Place) {
    let cellar = Place::whole_world(id("another world"));
    let here = note("here", "seen");
    let mut there = note("there", "kept in the cellar");
    there.place = cellar;
    let keys = (here.key.clone(), there.key.clone());
    (Batch::new().put(here).put(there), keys.0, keys.1, cellar)
}

fn ada_at(place: Place, floor: u8) -> Reader {
    Reader::Value(ScopeValue {
        reader: person("ada").id,
        at: Moment(10),
        sights: vec![Sight { place, window: Window::ALWAYS, floor }],
    })
}

#[test]
fn t21_a_receipt_is_stored_as_a_head_at_the_acts_place_and_one_line_at_the_place_of_each_changed_row() {
    let mut g = gate();
    let tables = g.tables.clone();
    set_kinds(&mut g, &tables.kinds).unwrap();
    let (batch, here, there, cellar) = two_places();
    let done = commit_at(&mut g, plan("t21", ReceiptEnd::Applied, batch), times(10)).unwrap();
    assert_eq!(done.receipt.changed, vec![here.clone(), there.clone()], "the receipt handed back names both rows");
    let view = g.store.snapshot();

    let head: Receipt = view.get(&receipt_key(&done.receipt.id)).expect("the head").read_in_form().expect("a head reads as a receipt");
    assert!(head.changed.is_empty(), "the head names no changed row");
    let mut named = Vec::new();
    for (_, row) in view.scan(&crate::kinds::TABLE_RECEIPT_LINE, b"") {
        let line: ReceiptLine = row.read().unwrap();
        assert_eq!(line.receipt, done.receipt.id);
        assert!(!row.body.windows(4).any(|w| w == b"seen" || w == b"kept"));
        named.push((row.place, line.key, line.kind));
    }
    named.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(named, vec![(place(), here.clone(), NOTES_NOTE), (cellar, there, NOTES_NOTE)]);
    assert!(view.scan(&crate::kinds::TABLE_RECEIPT_LINE_HERE, b"").is_empty(), "the rows travel, so their lines do");

    assert_eq!(read_receipt(&view, &done.receipt.id), Some(done.receipt.clone()), "the whole store gives every line");
    let read = g.read_state(times(10));
    let at = |place| NarrowedView::new(&read, BodyOf::Core, ada_at(place, core_rows::scope::level::UNSTAMPED), vec![]).core_rows_seen_by_every_reader();
    let reader = at(place());
    let shown = read_receipt(&reader, &done.receipt.id).expect("the reader of the act's place is shown the head");
    assert_eq!(shown.changed, vec![here], "and the line of the row it may read; the other is neither shown nor counted");
    assert_eq!(Receipt { changed: Vec::new(), ..shown }, head, "the head is the same for every reader");
    assert_eq!(read_receipt(&at(cellar), &done.receipt.id), None, "a reader who may not read the act's place is shown no head");
}

#[test]
fn t21_a_caller_is_handed_a_receipt_that_names_no_row_outside_its_reach_at_the_first_answer_and_at_the_repeat() {
    let mut g = gate();
    let (batch, here, there, _) = two_places();
    let req = request("t21-reach", b"in");
    let p = plan("t21-reach", ReceiptEnd::Applied, batch);
    let call = p.header.call;
    let done = commit_call_at(&mut g, p, times(10), request_digest(&req, &person("ada"))).expect("the call lands");
    assert!(done.receipt.changed.contains(&there), "the Gate's own receipt of the commit names every row");

    let ada = ada_at(place(), core_rows::scope::level::PUBLIC);
    let view = g.store.snapshot();
    let first = receipt_as_seen(&view, &done.receipt.id, &ada).unwrap();
    assert!(first.changed.contains(&here), "the row inside the caller's reach is named: {:?}", first.changed);
    assert!(!first.changed.contains(&there), "the first answer does not name the row outside it");
    assert!(first.changed.iter().all(|key| view.get(key).is_some_and(|row| row.place == place())), "every line handed over sits inside the reach");
    assert_eq!(Receipt { changed: Vec::new(), ..first.clone() }, Receipt { changed: Vec::new(), ..done.receipt.clone() }, "the head is the act's own");

    let kept = find_call(&view, &call).expect("the key of the call");
    assert_eq!(receipt_as_seen(&view, &kept.receipt, &ada), Some(first), "the repeat hands the same receipt, the hidden row unnamed");

    let nobody = Reader::Value(ScopeValue::nothing(id("a stranger"), Moment(10)));
    assert!(receipt_as_seen(&view, &kept.receipt, &nobody).expect("the head").changed.is_empty(), "a reach that holds no place is handed no line");
    let owner = Reader::Everything { reader: person("ada").id, at: Moment(10) };
    let whole = receipt_as_seen(&view, &kept.receipt, &owner).expect("the head");
    assert_eq!(whole.changed, done.receipt.changed, "the Owner is handed every line");
}

pub(super) mod members;
