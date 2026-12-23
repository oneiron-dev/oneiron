//! Memory's rows, through a store in memory, as the Gate would apply the batches.

use core_base::fingerprint::{Id, Purpose};
use core_rows::memory::{TABLE_CLAIM};
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_memory::words as w;
use core_memory::*;
use core_base::register::{Name};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, DocumentForm, KindDecl, RowKey, Shape, Stamp, View};
use core_store::{Snapshot, Store, WriteHandle};

const P: Purpose = Purpose::new("test.memory");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

struct Vault {
    store: Store,
    handle: WriteHandle,
}

impl Vault {
    fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle }
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn apply(&mut self, cx: &WriteContext, batch: Batch) {
        let stamp = Stamp { who: cx.writer.id, when: cx.at, basis: id("act"), machine: id("machine") };
        self.handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
    }
}

fn whole() -> Place {
    Place::whole_world(id("world"))
}
fn project(name: &str) -> Place {
    Place { project: Axis::One(id(name)), ..whole() }
}
fn human(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("alder"), class: WriterClass::Human }, at: Moment(at) }
}
fn agent(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("dreamer"), class: WriterClass::Agent }, at: Moment(at) }
}
fn sees(places: &[Place]) -> ScopeValue {
    ScopeValue {
        reader: id("reader"),
        at: Moment(1000),
        sights: places.iter().map(|p| Sight { place: *p, window: Window::ALWAYS, floor: 9 }).collect(),
    }
}
fn kind(name: Name) -> KindDecl {
    kinds().into_iter().find(|k| k.name == name).expect("a kind of Memory")
}
fn note_kind() -> KindDecl {
    KindDecl::new(Name::new("test.note"), TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) })
}

fn record(v: &mut Vault, cx: &WriteContext, place: Place, text: &str, from: Vec<RowKey>, origin: &str) -> RowKey {
    let new = NewRecord {
        place,
        text: text.into(),
        fields: Default::default(),
        source: Source::Observed,
        level: 0,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, b) = put_record(&v.view(), &kind(KIND_RECORD), cx, new).expect("the record is put");
    v.apply(cx, b);
    record_key(rid)
}

fn entity(v: &mut Vault, cx: &WriteContext, place: Place, label: &str) -> EntityId {
    // The rule of ids: an origin outside the content (here a made-up act and a number), never the label.
    let eid = entity_id(&note_kind().name, format!("act-1/{label}").as_bytes());
    let b = put_entity(&v.view(), &note_kind(), cx, eid, place, &EntityBody::new(note_kind().name, label), &[]).unwrap();
    v.apply(cx, b);
    eid
}

fn new_claim(subject: EntityId, predicate: &'static str, value: &str, source: Source, stake: Stake, origin: &str) -> NewClaim {
    NewClaim {
        subject,
        predicate: Name::new(predicate),
        value: value.into(),
        holds: Window::ALWAYS,
        place: whole(),
        source,
        stake,
        level: 0,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    }
}

fn claim(v: &mut Vault, cx: &WriteContext, new: NewClaim) -> (ClaimId, RowKey) {
    let subject = new.subject;
    let (cid, b) = state_claim(&v.view(), &kind(KIND_CLAIM), cx, new).expect("the claim is stated");
    v.apply(cx, b);
    (cid, claim_key(subject, cid))
}

fn body_of(v: &Vault, key: &RowKey) -> ClaimBody {
    v.view().get(key).unwrap().body::<ClaimBody>().unwrap()
}

fn erase_fully(v: &mut Vault, key: &RowKey, at: u64) {
    let (_, b) = erase_begin(&v.view(), &human(at), key).unwrap();
    v.apply(&human(at), b);
    let b = purge(&v.view(), &human(at + 1), key).unwrap();
    v.apply(&human(at + 1), b);
}

#[test]
fn the_tables_have_no_faults_and_name_every_invariant() {
    assert!(BELIEF_LIFE.faults(INVARIANTS).is_empty());
    assert!(APPROVAL_LIFE.faults(INVARIANTS).is_empty());
    assert!(PRESENCE_LIFE.faults(INVARIANTS).is_empty());
    let ids: Vec<&str> = INVARIANTS.iter().map(|i| i.id).collect();
    let expected: Vec<String> = (1..=13).map(|n| format!("ME-{n}")).collect();
    assert_eq!(ids, expected.iter().map(String::as_str).collect::<Vec<_>>());
}

#[test]
fn an_agents_tool_and_import_claims_keep_their_labels_and_only_critical_ones_wait() {
    let mut v = Vault::new();
    let subject = entity(&mut v, &human(1), whole(), "Alder");
    let cx = agent(10);
    for (source, stake, origin, expected) in [
        (Source::ToolOutput, Stake::Ordinary, "c1", ApprovalState::Approved),
        (Source::Imported, Stake::Ordinary, "c2", ApprovalState::Approved),
        (Source::ToolOutput, Stake::Critical, "c3", ApprovalState::Proposed),
        (Source::Imported, Stake::Critical, "c4", ApprovalState::Proposed),
    ] {
        let new = new_claim(subject, "test.role", "lead", source, stake, origin);
        let (_, key) = claim(&mut v, &cx, new);
        let stored = body_of(&v, &key);
        assert_eq!(stored.writer, cx.writer);
        assert_eq!(stored.source, source);
        assert_eq!(stored.approval, expected);
    }
}

/// A record keeps the moment its writer says it occurred beside the moment the vault learned it, which is the write's
/// own; one whose writer says none has none. A redaction of its words leaves when it occurred as it was.
#[test]
fn a_record_keeps_when_it_occurred_beside_when_the_vault_learned_it() {
    let mut v = Vault::new();
    for (origin, occurred) in [("dated", Some(Moment(19))), ("undated", None)] {
        let new = NewRecord {
            place: whole(),
            text: "we met by the weir".into(),
            fields: Default::default(),
            source: Source::Observed,
            level: 0,
            written_from: vec![],
            origin: origin.as_bytes().to_vec(),
            occurred,
        };
        let (id, b) = put_record(&v.view(), &kind(KIND_RECORD), &human(2026), new).unwrap();
        v.apply(&human(2026), b);
        let key = record_key(id);
        let row = v.view().get(&key).unwrap();
        assert_eq!(row.body::<RecordBody>().unwrap().occurred, occurred, "{origin}");
        assert_eq!(row.stamp.when, Moment(2026), "{origin}: learned when it was written");
        let b = redact(&v.view(), &kind(KIND_RECORD), &human(2027), &key, "we met".into()).unwrap();
        v.apply(&human(2027), b);
        let redacted: RecordBody = v.view().get(&key).unwrap().body().unwrap();
        assert_eq!((redacted.text.as_str(), redacted.occurred), ("we met", occurred), "{origin}");
    }
}

/// ME15: a late arrival and a write made again never bring back a deleted or an erased row.
#[test]
fn me_4_a_deleted_row_is_never_made_again_by_a_late_arrival() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "x", vec![], "r");
    let b = delete(&v.view(), &human(20), &r, DeleteCause::Asked).unwrap();
    v.apply(&human(20), b);
    assert_eq!(admit_way_in(&v.view(), &r, WayIn::Arrival).unwrap_err().word, w::ROW_DELETED);
    let again = put_record(&v.view(), &kind(KIND_RECORD), &human(30), NewRecord {
        place: whole(), text: "x".into(), fields: Default::default(), source: Source::Observed, level: 0,
        written_from: vec![], origin: b"r".to_vec(),
        occurred: None,
    });
    assert_eq!(again.unwrap_err().word, w::ROW_DELETED);
    let e = record(&mut v, &human(40), whole(), "y", vec![], "e");
    erase_fully(&mut v, &e, 50);
    assert_eq!(admit_way_in(&v.view(), &e, WayIn::Arrival).unwrap_err().word, w::ROW_ERASED);
}

/// ME22: the owed purge is a marker on disk before the purge is tried, and a purge tried again after it
/// landed changes nothing.
#[test]
fn me_12_an_owed_purge_is_recorded_in_the_first_commit() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "x", vec![], "r");
    let (_, b) = erase_begin(&v.view(), &human(20), &r).unwrap();
    v.apply(&human(20), b);
    assert_eq!(v.store.markers(&w::WORK_ERASE_PURGE).len(), 1, "a crash here leaves the purge owed on disk");
    assert_eq!(erase_begin(&v.view(), &human(21), &r).unwrap_err().word, w::ERASE_BEGUN);
    let b = purge(&v.view(), &human(22), &r).unwrap();
    v.apply(&human(22), b);
    assert!(purge(&v.view(), &human(23), &r).unwrap().is_empty(), "a purge that landed changes nothing when tried again");
}

#[test]
fn a_contact_is_a_kind_kept_here_and_not_a_person() {
    let mut v = Vault::new();
    let new = NewContact { place: whole(), label: "the desk of the bank".into(), address: "address-of-the-bank".into(), source: Source::UserStated, level: 0, origin: b"alder|address-of-the-bank".to_vec() };
    let (c, b) = add_contact(&v.view(), &kind(KIND_CONTACT), &kind(KIND_CLAIM), &human(10), new).unwrap();
    v.apply(&human(10), b);
    assert_eq!(contacts_for_address(&v.view(), "address-of-the-bank"), vec![c]);
    assert_eq!(read_entity(&v.view(), &c).unwrap().1.kind, KIND_CONTACT);
    assert!(contacts_for_address(&v.view(), "address-of-no-one").is_empty(), "an unknown contact");
    let b = delete(&v.view(), &human(11), &entity_key(c), DeleteCause::Asked).unwrap();
    v.apply(&human(11), b);
    assert!(contacts_for_address(&v.view(), "address-of-the-bank").is_empty());
    assert!(v.view().scan(&TABLE_CLAIM, b"").is_empty(), "its claims went with it");
}

// Superseding must keep the old claim's value as history, not clear it in place.
#[test]
fn replacing_a_belief_never_rewrites_the_old_claim() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(1), whole(), "Alder");
    let (c1, k1) = claim(&mut v, &human(10), new_claim(e, "test.lives_in", "Kyoto", Source::UserStated, Stake::Ordinary, "c1"));
    let (c2, b) = supersede_claim(&v.view(), &kind(KIND_CLAIM), &human(20), c1, new_claim(e, "test.lives_in", "Osaka", Source::UserStated, Stake::Ordinary, "c2")).unwrap();
    v.apply(&human(20), b);
    let old = body_of(&v, &k1);
    assert_eq!(old.value, "Kyoto", "the old claim keeps what it believed");
    assert_eq!((old.belief, old.replaced_by, old.believed.until), (BeliefState::Replaced, Some(c2), Some(Moment(20))), "only the close changed in place");
}

// Guards against a model closing a person's stated claim as replaced.
#[test]
fn a_models_claim_never_replaces_what_a_person_stated() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(1), whole(), "Alder");
    let (c1, _) = claim(&mut v, &human(10), new_claim(e, "test.lives_in", "Kyoto", Source::UserStated, Stake::Ordinary, "c1"));
    let over = supersede_claim(&v.view(), &kind(KIND_CLAIM), &agent(20), c1, new_claim(e, "test.lives_in", "Osaka", Source::Generated, Stake::Ordinary, "c2"));
    assert_eq!(over.unwrap_err().word, w::MODEL_OVER_PERSON);
    let fix = supersede_claim(&v.view(), &kind(KIND_CLAIM), &human(21), c1, new_claim(e, "test.lives_in", "Osaka", Source::UserStated, Stake::Ordinary, "c3"));
    assert!(fix.is_ok(), "a person may replace what a person stated");
}

// Guards against unaccepted belief becoming a proved source of a derived row.
#[test]
fn a_row_is_not_built_on_a_proposed_or_rejected_claim() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(1), whole(), "Alder");
    let (c, k) = claim(&mut v, &agent(10), new_claim(e, "test.salary", "x", Source::Inferred, Stake::Critical, "c"));
    assert_eq!(body_of(&v, &k).approval, ApprovalState::Proposed);
    let build = |v: &Vault| put_record(&v.view(), &kind(KIND_RECORD), &agent(11), NewRecord {
        place: whole(), text: "t".into(), fields: Default::default(), source: Source::Inferred, level: 0,
        written_from: vec![k.clone()], origin: b"d".to_vec(),
        occurred: None,
    });
    assert_eq!(build(&v).unwrap_err().word, w::SOURCE_NOT_APPROVED);
    let b = reject_claim(&v.view(), e, c).unwrap();
    v.apply(&human(12), b);
    assert_eq!(body_of(&v, &k).approval, ApprovalState::Rejected);
    assert_eq!(build(&v).unwrap_err().word, w::SOURCE_NOT_APPROVED);
}
