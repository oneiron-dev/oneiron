use super::*;
use crate::open::{OpenArgs, OpenRequest, Start, StoreAt};
use crate::tick::TickBudget;
use crate::types::{CallId, Ports};
use core_base::fingerprint::Purpose;
use core_base::register::Name;
use core_decls::grant::Holder;
use core_memory::index::{WORK_INDEX_OWED, unnamed_space, vector_key};
use core_memory::moves::{DocumentChange, edit_document};
use core_memory::shapes::{KIND_RECORD, RecordBody, TABLE_CLAIM};
use core_memory::stored::bytes;
use core_memory::{
    EntityBody, NewRecord, Source, WriteContext, Writer, WriterClass, entity_id, put_entity,
    put_record, record_key,
};

use crate::walk::bench::{at, done, signed_call};
use core_pack_api::{ActInput, BodyForm, CompiledBody, Declaration, Pin, Version};
use core_rows::scope::{Place, level};
use core_rows::store::{DocumentForm, Indexed, KindDecl, Op, Shape};
use core_secret::Keystore;
use std::sync::Mutex;

const TEST_PURPOSE: Purpose = Purpose::new("test.model_index");
const PACK_KINDS: Name = Name::new("standin.model_index_kinds");
const KIND_VEC_CLAIM: Name = Name::new("standin.model_index_kinds.claim");
const KIND_VEC_ENTITY: Name = Name::new("standin.model_index_kinds.entity");
const UNUSED: Name = Name::new("standin.unused");

fn test_id(label: &str) -> Id {
    Id::of(TEST_PURPOSE, &[label.as_bytes()])
}

fn world() -> Place {
    Place::whole_world(test_id("world"))
}

type Adapter = Arc<dyn Embedder + Send + Sync>;
type Generation = Arc<Mutex<Id>>;

struct SpyEmbedder {
    space: Id,
    answer: Mutex<Option<Vec<f32>>>,
    calls: Mutex<Vec<String>>,
}

impl SpyEmbedder {
    fn new(space: Id, answer: Vec<f32>) -> Arc<Self> {
        Arc::new(Self {
            space,
            answer: Mutex::new(Some(answer)),
            calls: Mutex::default(),
        })
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn set_answer(&self, answer: Option<Vec<f32>>) {
        *self.answer.lock().unwrap() = answer;
    }
}
impl Embedder for SpyEmbedder {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        self.calls.lock().unwrap().push(text.to_owned());
        self.answer.lock().unwrap().clone()
    }
    fn embed_question(&self, question: &str, _within_ms: u64) -> Option<Vec<f32>> {
        self.embed(question)
    }
    fn space(&self) -> Id {
        self.space
    }
}

fn stub(pin: Pin) -> Arc<dyn CompiledBody + Send + Sync> {
    Arc::new(crate::walk::verbs::verbs(pin, |_| {
        Err(Refusal::new(UNUSED, "unused"))
    }))
}

fn link(vault: Id, kind: ChannelKind, generation: Generation) -> Link {
    crate::host::model_channel::test_link(kind, move || (vault, *generation.lock().unwrap(), kind))
}

fn kinds() -> Declaration {
    let mut decl = Declaration::new(PACK_KINDS, Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    let mut claim = KindDecl::new(KIND_VEC_CLAIM, TABLE_CLAIM, Shape::Claim);
    let mut entity = KindDecl::new(
        KIND_VEC_ENTITY,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    for kind in [&mut claim, &mut entity] {
        kind.indexed = Indexed {
            words: true,
            vector: true,
            graph: false,
        };
    }
    decl.kinds = vec![claim, entity];
    decl
}

fn args(store: StoreAt, keys: Keystore, embedder: Adapter, ms: u64) -> OpenArgs {
    OpenArgs::new(store, keys, at(ms)).ports(Ports {
        embedder: Some(embedder),
        ..Ports::default()
    })
}

fn folder_args(dir: &tempfile::TempDir, embedder: Adapter, ms: u64) -> OpenArgs {
    let store = StoreAt::Folder(dir.path().join("vault"));
    let keys = Keystore::open(&dir.path().join("keys")).unwrap();
    args(store, keys, embedder, ms)
}

fn open(args: OpenArgs) -> Gate {
    let mut gate = args
        .start(Start::OwnersKey)
        .first_person("Local Owner")
        .open()
        .unwrap();
    gate.tick(at(11), TickBudget::default());
    gate
}

fn install(gate: &mut Gate, decl: Declaration) {
    let owner = gate.signing_key.unwrap();
    let call = CallId::of(&[b"install-kinds"]);
    let input = ActInput {
        args: decl.encode(),
        ..Default::default()
    };
    done(signed_call(
        gate,
        owner,
        call,
        core_pack::verbs::INSTALL,
        core_vault::log::log_place(),
        input,
        at(12),
    ));
    gate.tick(at(13), TickBudget::default());
}

fn bound_gate(embedder: Adapter) -> (Gate, Generation) {
    let decl = kinds();
    let args = args(
        StoreAt::InMemory,
        Keystore::in_memory(),
        embedder.clone(),
        10,
    )
    .compiled(vec![decl.clone()])
    .bodies(vec![stub(decl.pin())]);
    let mut gate = open(args);
    install(&mut gate, decl);
    let vault = gate.folded.vault.vault().unwrap().0;
    let generation = Arc::new(Mutex::new(test_id("gen-1")));
    assert!(gate.bind_index_embedder(
        embedder,
        link(vault, ChannelKind::InProcess, generation.clone())
    ));
    (gate, generation)
}

fn writer(gate: &Gate, ms: u64) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: gate.first_person().unwrap().0,
            class: WriterClass::Human,
        },
        at: Moment(ms),
    }
}

fn land_batch(gate: &mut Gate, tag: &[u8], batch: Batch, ms: u64) {
    let mut commit = CoreCommit::new(gate, Name::new("gate.test_model_index"), tag).batch(batch);
    commit.actor = Holder::person(gate.first_person().unwrap());
    commit.place = world();
    land(gate, commit, at(ms)).unwrap();
}

fn write_record(gate: &mut Gate, tag: &str, text: &str, band: u8, ms: u64) -> RowKey {
    write_record_in(gate, world(), tag, text, band, Vec::new(), ms)
}

fn write_record_in(
    gate: &mut Gate,
    place: Place,
    tag: &str,
    text: &str,
    band: u8,
    written_from: Vec<RowKey>,
    ms: u64,
) -> RowKey {
    let kind = gate.tables.kinds.get(&KIND_RECORD).unwrap();
    let row = NewRecord {
        place,
        text: text.to_owned(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: band,
        written_from,
        origin: tag.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, batch) = put_record(&gate.store.snapshot(), kind, &writer(gate, ms), row).unwrap();
    let mut commit =
        CoreCommit::new(gate, Name::new("gate.test_model_index"), tag.as_bytes()).batch(batch);
    commit.actor = Holder::person(gate.first_person().unwrap());
    commit.place = place;
    land(gate, commit, at(ms)).unwrap();
    record_key(rid)
}

fn set_model_routes(gate: &mut Gate, value: core_decls::setting::Value, tag: &[u8], ms: u64) {
    let slot = core_decls::setting::SlotValue {
        key: model_routes::KEY_MODEL_ROUTES,
        place: core_setting::SettingPlace::Vault,
        value,
    };
    let call = CallId::of(&[b"set-model-routes", tag]);
    let owner = gate.signing_key.unwrap();
    done(signed_call(
        gate,
        owner,
        call,
        crate::core_body::part_a::setting::SET,
        core_vault::log::log_place(),
        proofs_host::openings::plain(&slot),
        at(ms),
    ));
}

fn tick(gate: &mut Gate, ms: u64) -> crate::tick::TickReport {
    let report = gate.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    report
}

fn has_vector(gate: &Gate, key: &RowKey) -> bool {
    gate.store
        .snapshot()
        .get(&vector_key(&encode_row_key(key)))
        .is_some()
}

fn drain_vectors(gate: &mut Gate, ms: u64, budget: usize) -> crate::tick::TickReport {
    let mut report = crate::tick::TickReport::default();
    let mut pass = crate::tick::Pass {
        times: at(ms),
        budget,
        used: 0,
        core_jobs: &[],
        report: &mut report,
        stop_after: None,
        stopped: false,
        door: None,
    };
    super::super::vectors(gate, &mut pass);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    report
}

#[test]
fn batched_vector_drain_commits_up_to_64_markers_in_single_commit() {
    let questions = proofs_host::long_turns::questions();
    for count in [20, 70] {
        let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let (mut gate, _) = bound_gate(embedder.clone());
        for (i, question) in questions.iter().cycle().take(count).enumerate() {
            let tag = format!("excerpt-{i}");
            write_record(&mut gate, &tag, question, level::PRIVATE, 20 + i as u64);
        }
        let pending = gate.store.markers(&WORK_VECTOR);
        assert_eq!(pending.len(), count);
        let before = gate.seq();
        let report = drain_vectors(&mut gate, 100, count);
        let commits = count.div_ceil(64);
        assert_eq!(gate.seq() - before, commits as u64);
        assert_eq!(report.receipts.len(), commits);
        assert_eq!(report.drained, count);
        assert_eq!(embedder.calls().len(), count);
        let snap = gate.store.snapshot();
        assert!(!snap.owes(&WORK_VECTOR));
        for (i, marker) in pending.iter().enumerate() {
            let row = snap.get(&vector_key(&marker.key)).expect("vector written");
            assert_eq!(row.stamp.basis, report.receipts[i / 64].id.0);
        }
    }
}

#[test]
fn batched_vector_drain_yields_between_batches_and_respects_the_remaining_budget() {
    use std::sync::atomic::AtomicBool;

    let (mut gate, _) = bound_gate(SpyEmbedder::new(unnamed_space(), vec![1.0]));
    let owed = (0..70).fold(Batch::new(), |batch, i| {
        let id = proofs_host::seats::id(&format!("absent-{i}"));
        batch.owe(
            WORK_VECTOR,
            encode_row_key(&RowKey::by_id(TABLE_ENTITY, id)),
        )
    });
    land_batch(&mut gate, b"missing-texts", owed, 20);
    gate.yield_to_door(Some(Arc::new(AtomicBool::new(true))));
    let first = drain_vectors(&mut gate, 21, 70);
    assert!(first.more);
    assert_eq!(first.drained, 64);
    gate.yield_to_door(None);
    let second = drain_vectors(&mut gate, 22, 4);
    assert!(second.more);
    assert_eq!(second.drained, 4);
    assert_eq!(gate.store.markers(&WORK_VECTOR).len(), 2);
}

#[test]
fn batched_vector_drain_mixed_no_answer_blocked_and_nothing_owed() {
    struct Selective(Arc<SpyEmbedder>);
    impl Embedder for Selective {
        fn embed(&self, text: &str) -> Option<Vec<f32>> {
            self.0
                .embed(text)
                .filter(|_| text != "waiting for an answer")
        }
    }

    let spy = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let embedder = Arc::new(Selective(spy.clone()));
    let (mut gate, generation) = bound_gate(embedder.clone());
    let vault = gate.folded.vault.vault().unwrap().0;
    let target = proofs_host::seats::id("remote endpoint");
    let link = link(vault, ChannelKind::External(target), generation.clone());
    assert!(gate.bind_index_embedder(embedder, link));
    let empty = core_decls::setting::Value::Map(BTreeMap::new());
    let (routes, _) = model_routes::preview(&empty, &WORK_VECTOR, target, &[(world(), None)], &[])
        .expect("admit private records only");
    set_model_routes(&mut gate, routes, b"admitted", 15);

    let good = [("row-a", "blue sky"), ("row-b", "green grass")]
        .map(|(tag, text)| encode_row_key(&write_record(&mut gate, tag, text, level::PRIVATE, 20)));
    let unanswered = encode_row_key(&write_record(
        &mut gate,
        "pending",
        "waiting for an answer",
        level::PRIVATE,
        21,
    ));
    let blocked = encode_row_key(&write_record(
        &mut gate,
        "above-floor",
        "denied by route",
        level::SENSITIVE,
        22,
    ));
    let absent = RowKey::by_id(TABLE_ENTITY, proofs_host::seats::id("absent entity"));
    let owed = Batch::new().owe(WORK_VECTOR, encode_row_key(&absent));
    land_batch(&mut gate, b"no-text", owed, 23);
    let mut pending = gate.store.markers(&WORK_VECTOR);
    assert_eq!(pending.len(), 5);
    pending.retain(|m| m.key == unanswered || m.key == blocked);

    let before = gate.seq();
    let report = drain_vectors(&mut gate, 24, 4);
    assert_eq!(report.drained, 3);
    assert_eq!(report.receipts.len(), 1);
    assert_eq!(gate.seq(), before + 1);
    let snap = gate.store.snapshot();
    assert_eq!(snap.markers(&WORK_VECTOR), pending);
    for key in good {
        let row = snap.get(&vector_key(&key)).unwrap();
        assert_eq!(row.stamp.basis, report.receipts[0].id.0);
    }
    assert!(snap.get(&vector_key(&blocked)).is_none());
    assert!(snap.get(&vector_key(&unanswered)).is_none());
    let deferred = &gate.index_embedder.deferred_no_answer;
    assert!(deferred.get(&unanswered).is_some());
    assert!(deferred.get(&blocked).is_none());
    let mut calls = spy.calls();
    calls.sort();
    assert_eq!(calls, ["blue sky", "green grass", "waiting for an answer"]);

    // An unchanged deferral costs no call. A new session can ask again but still owes no commit.
    drain_vectors(&mut gate, 25, 4);
    assert_eq!(spy.calls().len(), 3);
    *generation.lock().unwrap() = proofs_host::seats::id("next session");
    let retry = drain_vectors(&mut gate, 26, 4);
    assert_eq!(spy.calls().len(), 4);
    assert!(retry.receipts.is_empty());
    assert_eq!(gate.seq(), before + 1);
    assert_eq!(gate.store.markers(&WORK_VECTOR), pending);
}

#[test]
fn batched_vector_drain_conflict_falls_back_without_stalling_siblings() {
    use crate::commit::{GroupWriteRequest, SubmitOutcome, WriteClass};
    use crate::types::{ActHeader, CommitPlan, Origin};

    let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let (mut gate, _) = bound_gate(embedder.clone());
    crate::commit::p19_tests::enroll_machine_pq_pins(&mut gate, 16);
    let key = write_record(&mut gate, "racing", "before edit", level::PRIVATE, 20);
    let racing = gate.store.markers(&WORK_VECTOR);
    assert_eq!(racing.len(), 1);
    let siblings = [("peer-a", "first sibling"), ("peer-b", "second sibling")]
        .map(|(tag, text)| encode_row_key(&write_record(&mut gate, tag, text, level::PRIVATE, 21)));

    // The writer fence in land flushes the queued edit AFTER vector_fill_batch reads the
    // source. Only the source version changes, not the text row or the marker token.
    let row = gate.store.snapshot().get(&key).unwrap();
    let mut edited = row.body::<RecordBody>().unwrap();
    edited.text = "after edit".into();
    let draft = core_memory::stored::draft(key.clone(), KIND_RECORD, world(), &edited);
    let actor = Holder::person(gate.first_person().unwrap());
    let edit = GroupWriteRequest {
        logical_write_id: proofs_host::seats::id("queued edit"),
        request_digest: proofs_host::seats::id("edit request"),
        write_class: WriteClass::PageData,
        enqueued_at: at(22),
        payload_commitment: None,
        plan: CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"queued-edit"]),
                verb: Name::new("gate.test_model_index"),
                actor,
                for_whom: actor,
                place: world(),
                origin: Origin::Host,
                under: Vec::new(),
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: Batch::new().put(draft),
            acts: Vec::new(),
            arrived: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        },
    };
    assert!(matches!(
        gate.submit_group_write(edit).unwrap(),
        SubmitOutcome::QueuedProvisional { .. }
    ));
    let report = drain_vectors(&mut gate, 23, 3);
    assert_eq!(report.receipts.len(), 2);
    assert_eq!(report.drained, 2);
    let snap = gate.store.snapshot();
    assert_ne!(snap.get(&key).unwrap().version(), row.version());
    assert_eq!(snap.markers(&WORK_VECTOR), racing);
    assert!(snap.get(&vector_key(&racing[0].key)).is_none());
    for sibling in siblings {
        assert!(snap.get(&vector_key(&sibling)).is_some());
    }
    let mut calls = embedder.calls();
    calls.sort();
    assert_eq!(
        calls,
        [
            "before edit",
            "first sibling",
            "first sibling",
            "second sibling",
            "second sibling"
        ]
    );
}

#[test]
fn entity_document_edit_and_deferred_index_remain_runnable() {
    let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
    let (mut gate, _) = bound_gate(embedder.clone());
    let ent_kind = gate
        .tables
        .kinds
        .get(&KIND_VEC_ENTITY)
        .expect("entity kind")
        .clone();

    // Legitimate entity + later document edit updates TABLE_TEXT without rewriting entity row.
    let eid = entity_id(&KIND_VEC_ENTITY, b"doc-entity");
    let mut ebody = EntityBody::new(KIND_VEC_ENTITY, "journal");
    ebody.level = level::PRIVATE;
    let cx20 = writer(&gate, 20);
    let b1 = put_entity(
        &gate.store.snapshot(),
        &ent_kind,
        &cx20,
        eid,
        world(),
        &ebody,
        &[],
    )
    .expect("put_entity");
    land_batch(&mut gate, b"put-doc-entity", b1, 20);

    let cx25 = writer(&gate, 25);
    let b2 = edit_document(
        &gate.store.snapshot(),
        &ent_kind,
        &cx25,
        eid,
        DocumentChange {
            offset: 0,
            remove: 0,
            insert: "harbor notes".to_string(),
            source: Source::UserStated,
            written_from: Vec::new(),
        },
    )
    .expect("edit_document");
    land_batch(&mut gate, b"edit-doc-entity", b2, 25);

    assert!(gate.owes_work(), "valid entity document edit is runnable");
    tick(&mut gate, 26);
    assert_eq!(embedder.calls(), vec!["journal harbor notes".to_string()]);
    assert!(gate.store.markers(&WORK_VECTOR).is_empty());

    // Legitimate deferred reindex via WORK_INDEX_OWED remains runnable too.
    let rec_key = write_record(
        &mut gate,
        "deferred-rec",
        "lantern catalog",
        level::PRIVATE,
        30,
    );
    tick(&mut gate, 31);
    assert_eq!(embedder.calls().len(), 2);

    // Remove index entries and owe WORK_INDEX_OWED so index_one rebuilds TABLE_TEXT.
    let rm_snap = gate.store.snapshot();
    let mut rm = core_memory::index::Upkeep::new(&rm_snap);
    rm.remove(&rec_key);
    let rm_batch = rm.finish().owe(WORK_INDEX_OWED, encode_row_key(&rec_key));
    land_batch(&mut gate, b"reowe-index", rm_batch, 32);

    tick(&mut gate, 33);
    assert!(gate.owes_work(), "rebuilt TABLE_TEXT owes vector work");
    tick(&mut gate, 34);
    assert_eq!(embedder.calls().len(), 3);
    assert!(gate.store.markers(&WORK_VECTOR).is_empty());
}

#[test]
fn no_answer_suppresses_spin_until_readiness_or_state_changes() {
    let dir = tempfile::tempdir().unwrap();
    let spy = SpyEmbedder::new(unnamed_space(), vec![1., 0.]);
    let mut g = open(folder_args(&dir, spy.clone(), 10));
    let vault = g.folded.vault.vault().unwrap().0;
    let generation = Arc::new(Mutex::new(test_id("generation 1")));
    let bind = |g: &mut Gate| {
        assert!(g.bind_index_embedder(
            spy.clone(),
            link(vault, ChannelKind::InProcess, generation.clone())
        ))
    };
    bind(&mut g);
    let write = |g: &mut Gate, label: &str, ms| {
        write_record(g, &format!("record-{ms}"), label, level::PRIVATE, ms)
    };
    let wait = |g: &mut Gate, ms, count| {
        let report = tick(g, ms);
        assert!(!report.more);
        assert_ne!(report.next_wake, Some(Moment(ms)));
        assert_eq!(spy.calls().len(), count);
        assert_eq!(g.store.markers(&WORK_VECTOR).len(), 1);
        assert!(!g.owes_work());
    };
    let finish = |g: &mut Gate, key: &RowKey, ms, count| {
        assert!(g.owes_work());
        tick(g, ms);
        assert_eq!(spy.calls().len(), count);
        assert!(g.store.markers(&WORK_VECTOR).is_empty());
        assert!(has_vector(g, key));
    };
    spy.set_answer(None);
    let first = write(&mut g, "deferred record one", 20);
    assert!(g.owes_work());
    wait(&mut g, 21, 1);
    assert_eq!(spy.calls(), ["deferred record one"]);
    wait(&mut g, 22, 1);
    spy.set_answer(Some(vec![1., 0.]));
    *generation.lock().unwrap() = test_id("generation 2");
    finish(&mut g, &first, 23, 2);

    spy.set_answer(Some(Vec::new()));
    let second = write(&mut g, "deferred record two", 30);
    wait(&mut g, 31, 3);
    wait(&mut g, 32, 3);
    spy.set_answer(Some(vec![0., 1.]));
    bind(&mut g);
    finish(&mut g, &second, 33, 4);

    // A ready sibling must not wake a deferred row. A new token for that row must.
    spy.set_answer(None);
    let third = write(&mut g, "deferred record three", 40);
    wait(&mut g, 41, 5);
    spy.set_answer(Some(vec![1., 0.]));
    let fresh = write(&mut g, "fresh record four", 42);
    assert!(g.owes_work());
    wait(&mut g, 43, 6);
    assert_eq!(spy.calls().last().unwrap(), "fresh record four");
    assert!(has_vector(&g, &fresh));
    let owed = Batch::new().owe(WORK_VECTOR, encode_row_key(&third));
    land_batch(&mut g, b"reowe-k3", owed, 44);
    finish(&mut g, &third, 45, 7);

    spy.set_answer(None);
    let fifth = write(&mut g, "deferred record five", 50);
    wait(&mut g, 51, 8);
    drop(g);
    spy.set_answer(Some(vec![0.5, 0.5]));
    let mut reopened =
        Gate::open_existing(OpenRequest::from(folder_args(&dir, spy.clone(), 60))).unwrap();
    bind(&mut reopened);
    finish(&mut reopened, &fifth, 61, 9);
}

#[test]
fn reowing_work_vector_after_prune_keeps_stale_entry_blocked_same_gate_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let spy = SpyEmbedder::new(unnamed_space(), vec![1., 0.]);
    let mut decl = kinds();
    let name = Name::new("standin.model_index_kinds.custom");
    let mut custom = KindDecl::new(name.clone(), name, Shape::Table);
    custom.indexed = Indexed {
        words: false,
        vector: true,
        graph: false,
    };
    decl.kinds.push(custom);
    let with_kinds = |ms| {
        folder_args(&dir, spy.clone(), ms)
            .compiled(vec![decl.clone()])
            .bodies(vec![stub(decl.pin())])
    };
    let bind = |gate: &mut Gate, label| {
        let vault = gate.folded.vault.vault().unwrap().0;
        let generation = Arc::new(Mutex::new(test_id(label)));
        assert!(
            gate.bind_index_embedder(spy.clone(), link(vault, ChannelKind::InProcess, generation))
        );
    };
    let mut gate = open(with_kinds(10));
    install(&mut gate, decl.clone());
    bind(&mut gate, "initial session");
    let key = write_record(
        &mut gate,
        "reowe-stale",
        "steady stale text",
        level::PRIVATE,
        20,
    );
    let encoded = encode_row_key(&key);
    let before = gate.store.snapshot().get(&key).unwrap();
    let mut body = before.body::<RecordBody>().unwrap();
    body.source = Source::Observed;
    let mut row = before.clone();
    row.body = bytes(&body);
    assert_eq!(row.stamp, before.stamp);
    assert_ne!(row.version(), before.version());
    let mut change = CoreCommit::new(&gate, Name::new("gate.test_model_index"), b"same stamp");
    change.actor = Holder::person(gate.first_person().unwrap());
    change.place = world();
    change.arrived.push(Op::Put { key, row });
    land(&mut gate, change, at(20)).unwrap();

    let blocked = |gate: &mut Gate, ms| {
        assert!(!gate.owes_work());
        assert_eq!(tick(gate, ms).drained, 0);
        assert!(spy.calls().is_empty());
        assert_eq!(gate.store.markers(&WORK_VECTOR).len(), 1);
    };
    let token = |gate: &Gate| gate.store.markers(&WORK_VECTOR)[0].token;
    let first = token(&gate);
    let before = gate.seq();
    blocked(&mut gate, 25);
    assert!(gate.feed_pruned_through() >= before);
    let reowe = |gate: &mut Gate, tag: &[u8], ms, prior| {
        let batch = Batch::new().owe(WORK_VECTOR, encoded.clone());
        land_batch(gate, tag, batch, ms);
        let next = token(gate);
        assert_ne!(next, prior);
        blocked(gate, ms + 1);
        next
    };
    let second = reowe(&mut gate, b"first token change", 26, first);
    drop(gate);
    let mut reopened = Gate::open_existing(OpenRequest::from(with_kinds(40))).unwrap();
    bind(&mut reopened, "reopened session");
    reowe(&mut reopened, b"second token change", 41, second);
}

#[test]
fn external_embedder_enforces_scope_model_routes_blocks_sealed_and_gates_question_vector() {
    let embedder = SpyEmbedder::new(test_id("ext-space"), vec![1.0, 0.0]);
    let mut gate = open(args(
        StoreAt::InMemory,
        Keystore::in_memory(),
        embedder.clone(),
        10,
    ));
    let vault = gate.folded.vault.vault().expect("vault").0;
    let target = model_routes::target(
        &WORK_VECTOR,
        &model_routes::Endpoint {
            provider: "remote",
            filler: "standin.embed",
            codec: "openai.embed",
            scheme: "https",
            host: "embed.example.test",
            port: 443,
            base_path: "/v1",
            account: None,
            custody: None,
            server: None,
        },
    );
    let other_target = test_id("other-target");
    let session_gen = Arc::new(Mutex::new(test_id("ext-gen-1")));
    assert!(gate.bind_index_embedder(
        embedder.clone(),
        link(vault, ChannelKind::External(target), session_gen),
    ));
    assert_eq!(gate.bound_index_space(), Some(test_id("ext-space")));

    let permitted = Place::whole_world(test_id("permitted-world"));
    let unlisted = Place::whole_world(test_id("unlisted-world"));

    let mut row = |place, tag: &str, text: &str, band, from, ms| {
        write_record_in(&mut gate, place, tag, text, band, from, ms)
    };
    let private = row(
        permitted,
        "private",
        "permitted private row",
        level::PRIVATE,
        vec![],
        20,
    );
    let sensitive = row(
        permitted,
        "sensitive",
        "permitted sensitive row",
        level::SENSITIVE,
        vec![],
        21,
    );
    let sealed = row(
        permitted,
        "sealed",
        "permitted sealed row",
        level::SEALED,
        vec![],
        22,
    );
    let derived = row(
        permitted,
        "derived",
        "private row derived from sealed",
        level::PRIVATE,
        vec![sealed.clone()],
        23,
    );
    let outside = row(
        unlisted,
        "unlisted",
        "unlisted world row",
        level::PRIVATE,
        vec![],
        24,
    );
    let route = |gate: &mut Gate, to, floor, tag: &[u8], ms| {
        let empty = core_decls::setting::Value::Map(BTreeMap::new());
        let (routes, _) =
            model_routes::preview(&empty, &WORK_VECTOR, to, &[(permitted, floor)], &[]).unwrap();
        set_model_routes(gate, routes, tag, ms);
    };
    let blocked = |gate: &mut Gate, label: &str, ms| {
        assert!(!gate.has_bound_embedder_for(permitted));
        assert!(gate.question_vector(permitted, label, 100).is_none());
        assert!(!gate.owes_work());
        tick(gate, ms);
        assert!(embedder.calls().is_empty());
    };
    blocked(&mut gate, "no route", 25);
    route(&mut gate, other_target, None, b"wrong-target", 26);
    blocked(&mut gate, "wrong target", 27);
    route(&mut gate, target, None, b"right target", 28);
    assert!(gate.has_bound_embedder_for(permitted));
    assert!(!gate.has_bound_embedder_for(unlisted));
    assert!(gate.owes_work());
    tick(&mut gate, 29);
    assert_eq!(embedder.calls(), ["permitted private row"]);
    assert!(!gate.owes_work());
    assert!(has_vector(&gate, &private));
    for key in [&sensitive, &sealed, &derived, &outside] {
        assert!(!has_vector(&gate, key));
    }
    assert!(
        gate.question_vector(unlisted, "unlisted query", 100)
            .is_none()
    );
    assert_eq!(embedder.calls().len(), 1);
    let answer = gate
        .question_vector(permitted, "permitted query", 100)
        .unwrap();
    assert_eq!(answer.1, test_id("ext-space"));
    assert_eq!(
        embedder.calls(),
        ["permitted private row", "permitted query"]
    );

    route(&mut gate, target, Some(level::SEALED), b"sealed-floor", 30);
    tick(&mut gate, 31);
    assert_eq!(
        embedder.calls(),
        [
            "permitted private row",
            "permitted query",
            "permitted sensitive row"
        ]
    );
    assert!(has_vector(&gate, &sensitive));
    for key in [&sealed, &derived, &outside] {
        assert!(!has_vector(&gate, key));
    }
    assert!(!gate.owes_work());
}
