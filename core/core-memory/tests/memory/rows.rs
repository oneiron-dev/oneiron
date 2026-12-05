//! Memory's rows, through a store in memory, as the Gate would apply the batches.

use core_base::fingerprint::{Id, Purpose};
use core_rows::memory::{Hit, Query};
use core_memory::index::{self};
use core_rows::memory::{TABLE_CLAIM, TABLE_RECORD};
use core_memory::shapes::{KIND_CLAIM, KIND_EDGE, KIND_RECORD, TABLE_DOCUMENT, TABLE_MARK};
use core_memory::words as w;
use core_memory::*;
use core_base::register::{Name, WORD_NO_SUCH_MOVE};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, DocumentForm, KindDecl, RowKey, Shape, Stamp, Travel, View, Want};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::BTreeSet;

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

fn has_owe(b: &Batch, work: &Name) -> bool {
    b.wants.iter().any(|x| matches!(x, Want::Owe { work: wk, .. } if wk == work))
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
fn every_row_carries_its_place_and_its_writer() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), project("a"), "the meeting moved", vec![], "r");
    let row = v.view().get(&r).unwrap();
    assert_eq!(row.place, project("a"));
    assert_eq!(row.stamp.when, Moment(10));
    assert_eq!(row.body::<RecordBody>().unwrap().writer, human(10).writer);
}

#[test]
fn me_1_replacing_a_belief_never_rewrites_the_old_claim() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(1), whole(), "Alder");
    let (c1, k1) = claim(&mut v, &human(10), new_claim(e, "test.lives_in", "Kyoto", Source::UserStated, Stake::Ordinary, "c1"));
    let (c2, b) = supersede_claim(&v.view(), &kind(KIND_CLAIM), &human(20), c1, new_claim(e, "test.lives_in", "Osaka", Source::UserStated, Stake::Ordinary, "c2")).unwrap();
    v.apply(&human(20), b);
    let old = body_of(&v, &k1);
    assert_eq!((old.value.as_str(), old.source, old.writer), ("Kyoto", Source::UserStated, human(10).writer), "the old content stays");
    assert_eq!((old.belief, old.replaced_by, old.believed.until), (BeliefState::Replaced, Some(c2), Some(Moment(20))));
    let new = body_of(&v, &claim_key(e, c2));
    assert_eq!(new.supersedes, Some(c1), "a link from new to old");
    assert!(old.believed_at(Moment(15)) && !old.believed_at(Moment(25)) && new.believed_at(Moment(25)));
    assert_eq!(claims_about(&v.view(), &sees(&[whole()]), e).len(), 2, "the old one stays readable as history");
    let again = supersede_claim(&v.view(), &kind(KIND_CLAIM), &human(30), c1, new_claim(e, "test.lives_in", "Nara", Source::UserStated, Stake::Ordinary, "c3"));
    assert_eq!(again.unwrap_err().word, WORD_NO_SUCH_MOVE, "a replaced claim is not replaced twice");
}

#[test]
fn me_2_a_models_output_never_replaces_what_a_person_stated() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(1), whole(), "Alder");
    let (c1, _) = claim(&mut v, &human(10), new_claim(e, "test.lives_in", "Kyoto", Source::UserStated, Stake::Ordinary, "c1"));
    let over = supersede_claim(&v.view(), &kind(KIND_CLAIM), &agent(20), c1, new_claim(e, "test.lives_in", "Osaka", Source::Generated, Stake::Ordinary, "c2"));
    assert_eq!(over.unwrap_err().word, w::MODEL_OVER_PERSON);
    // A model that disagrees lands beside the person's word, held for approval.
    let (_, beside) = claim(&mut v, &agent(21), new_claim(e, "test.lives_in", "Osaka", Source::Generated, Stake::Ordinary, "c3"));
    assert_eq!(body_of(&v, &beside).approval, ApprovalState::Proposed);
    // The label follows the writer: a model cannot say it is a person's statement.
    let posing = state_claim(&v.view(), &kind(KIND_CLAIM), &agent(22), new_claim(e, "test.age", "40", Source::UserStated, Stake::Ordinary, "c4"));
    assert_eq!(posing.unwrap_err().word, w::SOURCE_NOT_THE_WRITERS);
    // A person corrects a model.
    let (c5, _) = claim(&mut v, &agent(23), new_claim(e, "test.age", "40", Source::Generated, Stake::Ordinary, "c5"));
    let fix = supersede_claim(&v.view(), &kind(KIND_CLAIM), &human(24), c5, new_claim(e, "test.age", "41", Source::UserStated, Stake::Ordinary, "c6"));
    assert!(fix.is_ok());
}

#[test]
fn content_trust_weighs_writer_source_and_stake_together() {
    use ApprovalMove::{ApproveAtBirth as A, HoldForApproval as H};
    use Source::*;
    use WriterClass::*;
    assert_eq!(approval_at_birth(Human, UserStated, Stake::Critical), A);
    assert_eq!(approval_at_birth(Agent, Generated, Stake::Ordinary), A);
    assert_eq!(approval_at_birth(Agent, Generated, Stake::Critical), H);
    assert_eq!(approval_at_birth(Agent, ToolOutput, Stake::Ordinary), H);
    assert_eq!(approval_at_birth(Human, Imported, Stake::Ordinary), H);
    assert_eq!(approval_at_birth(Outside, ToolOutput, Stake::Ordinary), H);
    assert!(source_fits_writer(Outside, Observed).is_err());
    assert!(source_fits_writer(Human, Generated).is_err());
    assert!(may_replace(Agent, Generated, Human).is_ok());
    assert!(may_replace(Human, Observed, Agent).is_ok(), "only a person's own statement is guarded");
}

#[test]
fn a_held_replacement_closes_the_old_claim_only_when_accepted() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(1), whole(), "Alder");
    let (c1, k1) = claim(&mut v, &agent(10), new_claim(e, "test.role", "lead", Source::Generated, Stake::Ordinary, "c1"));
    let (c2, b) = supersede_claim(&v.view(), &kind(KIND_CLAIM), &agent(20), c1, new_claim(e, "test.role", "owner", Source::Generated, Stake::Critical, "c2")).unwrap();
    v.apply(&agent(20), b);
    assert_eq!(body_of(&v, &claim_key(e, c2)).approval, ApprovalState::Proposed);
    assert_eq!(body_of(&v, &k1).belief, BeliefState::Believed, "not closed while the replacement waits");
    let b = accept_claim(&v.view(), &kind(KIND_CLAIM), &human(30), e, c2).unwrap();
    v.apply(&human(30), b);
    assert_eq!(body_of(&v, &k1).belief, BeliefState::Replaced);
    let accepted = body_of(&v, &claim_key(e, c2));
    assert!(accepted.believed_at(Moment(30)) && !accepted.believed_at(Moment(25)), "believed from the acceptance on");
}

#[test]
fn a_proposed_claim_is_not_built_on() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(1), whole(), "Alder");
    let (c, k) = claim(&mut v, &agent(10), new_claim(e, "test.salary", "x", Source::Inferred, Stake::Critical, "c"));
    assert_eq!(body_of(&v, &k).approval, ApprovalState::Proposed);
    let built = put_record(&v.view(), &kind(KIND_RECORD), &agent(11), NewRecord {
        place: whole(), text: "t".into(), fields: Default::default(), source: Source::Inferred, level: 0,
        written_from: vec![k.clone()], origin: b"d".to_vec(),
    });
    assert_eq!(built.unwrap_err().word, w::SOURCE_NOT_APPROVED);
    let b = reject_claim(&v.view(), e, c).unwrap();
    v.apply(&human(12), b);
    assert_eq!(body_of(&v, &k).approval, ApprovalState::Rejected);
}

/// ME14: the affected row is marked before any destructive work (the soft mark of the first commit, which
/// purges nothing), and the permanent mark is written by the commit that purges.
#[test]
fn me_3_a_mark_is_written_before_anything_is_purged() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "a secret", vec![], "r");
    let (_, begin) = erase_begin(&v.view(), &human(20), &r).unwrap();
    // Since the second pass the first commit takes the row's index entries out (TRIAL[memory-14]);
    // no row of the content, its lineage or its marks is deleted.
    let deleted_outside_the_index = begin.wants.iter().any(|x| matches!(x, Want::Delete(k) if !k.table.is_under(&index::INDEX_PREFIX)));
    assert!(!deleted_outside_the_index, "the first commit purges nothing");
    assert!(begin.wants.iter().any(|x| matches!(x, Want::Put(d) if d.key.table == TABLE_MARK)), "the soft mark");
    v.apply(&human(20), begin);
    assert_eq!(presence(&v.view(), &r), Some(PresenceState::EraseBegun));
    assert!(v.view().get(&r).unwrap().body.is_empty(), "the emptied body");
    assert!(read_row(&v.view(), &sees(&[whole()]), &r).is_none());
    let p = purge(&v.view(), &human(21), &r).unwrap();
    assert!(p.wants.iter().any(|x| matches!(x, Want::Delete(k) if k == &r)));
    v.apply(&human(21), p);
    assert!(v.view().get(&r).is_none());
    assert!(matches!(mark_of(&v.view(), &r), Some(Mark::Erased { stage: PresenceState::ErasedSweepOwed, .. })), "the permanent mark");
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
    });
    assert_eq!(again.unwrap_err().word, w::ROW_DELETED);
    let e = record(&mut v, &human(40), whole(), "y", vec![], "e");
    erase_fully(&mut v, &e, 50);
    assert_eq!(admit_way_in(&v.view(), &e, WayIn::Arrival).unwrap_err().word, w::ROW_ERASED);
}

/// ME23: the sweep and the carry are owed by the commit that purges, not by an earlier one.
#[test]
fn me_5_the_sweep_job_commits_with_the_purge_not_before() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "x", vec![], "r");
    let (_, begin) = erase_begin(&v.view(), &human(20), &r).unwrap();
    assert!(has_owe(&begin, &w::WORK_ERASE_PURGE));
    assert!(!has_owe(&begin, &w::WORK_ERASE_SWEEP) && !has_owe(&begin, &w::WORK_ERASE_CARRY));
    v.apply(&human(20), begin);
    let p = purge(&v.view(), &human(21), &r).unwrap();
    assert!(has_owe(&p, &w::WORK_ERASE_SWEEP) && has_owe(&p, &w::WORK_ERASE_CARRY));
    v.apply(&human(21), p);
    assert_eq!(v.store.markers(&w::WORK_ERASE_SWEEP).len(), 1);
}

/// ME24: a machine adds its completion to the erase only after its own cleanup (a confirmation before the
/// sweep is refused), each completion is added to the case and none replaces it, and the erase is complete
/// in the vault only when every holder has added one.
#[test]
fn me_6_an_erase_is_complete_in_the_vault_only_when_every_holder_confirmed() {
    let mut v = Vault::new();
    let (m1, m2, m3) = (id("m1"), id("m2"), id("m3"));
    let r = record(&mut v, &human(10), whole(), "x", vec![], "r");
    erase_fully(&mut v, &r, 20);
    let early = confirm_erase(&v.view(), &human(22), &r, m1, &BTreeSet::from([m1, m2]));
    assert_eq!(early.unwrap_err().word, WORD_NO_SUCH_MOVE, "this machine sweeps first (table 1.5 order)");
    let b = sweep_done(&v.view(), &human(23), &r).unwrap();
    v.apply(&human(23), b);
    let held = BTreeSet::from([m1, m2]);
    let b = confirm_erase(&v.view(), &human(24), &r, m1, &held).unwrap();
    v.apply(&human(24), b);
    assert_eq!(presence(&v.view(), &r), Some(PresenceState::ErasedCompleteOnMachine));
    let b = confirm_erase(&v.view(), &human(25), &r, m2, &held).unwrap();
    v.apply(&human(25), b);
    assert_eq!(presence(&v.view(), &r), Some(PresenceState::ErasedCompleteInVault));

    let s = record(&mut v, &human(30), whole(), "y", vec![], "s");
    erase_fully(&mut v, &s, 40);
    let b = sweep_done(&v.view(), &human(42), &s).unwrap();
    v.apply(&human(42), b);
    let held = BTreeSet::from([m1, m3]);
    let b = confirm_erase(&v.view(), &human(43), &s, m1, &held).unwrap();
    v.apply(&human(43), b);
    let not_yet = close_erase_case(&v.view(), &human(44), &s, &held, &BTreeSet::new());
    assert_eq!(not_yet.unwrap_err().word, w::HOLDERS_UNCONFIRMED);
    let b = close_erase_case(&v.view(), &human(45), &s, &held, &BTreeSet::from([m3])).unwrap();
    v.apply(&human(45), b);
    let (stage, case) = erase_case(&v.view(), &s).unwrap();
    assert_eq!((stage, case.never_confirmed), (PresenceState::ErasedClosedWithRemovedMachine, BTreeSet::from([m3])));
}

#[test]
fn me_7_a_derived_row_is_read_only_where_every_source_admits_the_reader() {
    let mut v = Vault::new();
    let (a, b) = (project("a"), project("b"));
    let r1 = record(&mut v, &human(10), a, "from a", vec![], "r1");
    let r2 = record(&mut v, &human(11), b, "from b", vec![], "r2");
    let d = record(&mut v, &agent(12), a, "summary of both", vec![r1.clone(), r2.clone()], "d");
    let d2 = record(&mut v, &agent(13), a, "summary of the summary", vec![d.clone()], "d2");
    let only_a = sees(&[a]);
    assert!(read_row(&v.view(), &only_a, &r1).is_some());
    assert!(read_row(&v.view(), &only_a, &d).is_none(), "its source in b withholds it");
    assert!(read_row(&v.view(), &only_a, &d2).is_none(), "and from every row derived from it");
    assert!(read_row(&v.view(), &sees(&[a, b]), &d2).is_some());
    assert_eq!(count_rows(&v.view(), &only_a, &TABLE_RECORD, &Filter::default()), 1);
}

#[test]
fn the_stricter_of_two_places_cannot_stand_for_two_sources() {
    let mut v = Vault::new();
    let facet = Place { facet: Axis::One(id("health")), ..whole() };
    let meet = project("a").stricter(&facet).unwrap();
    let r1 = record(&mut v, &human(10), project("a"), "project a", vec![], "r1");
    let r2 = record(&mut v, &human(11), facet, "health", vec![], "r2");
    let d = record(&mut v, &agent(12), meet, "both", vec![r1, r2], "d");
    // Each source through a sight of its own: admitted.
    assert!(read_row(&v.view(), &sees(&[project("a"), facet]), &d).is_some());
    // One sight at the stricter place holds the derived row's place but not its sources' places.
    assert!(read_row(&v.view(), &sees(&[meet]), &d).is_none());
}

#[test]
fn me_7_a_row_born_after_its_source_was_erased_is_sealed() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "x", vec![], "r");
    let early = record(&mut v, &agent(11), whole(), "taken before", vec![r.clone()], "early");
    let carried = lineage_of(&v.view(), &early).unwrap();
    erase_fully(&mut v, &r, 20);
    let late = record(&mut v, &agent(30), whole(), "born after", vec![r.clone()], "late");
    assert_eq!(presence(&v.view(), &late), Some(PresenceState::Sealed));
    assert!(read_row(&v.view(), &sees(&[whole()]), &late).is_none(), "nobody reads it, the Owner included");
    assert_eq!(seal_arrival(&v.view(), &carried).sealed, Some(SealCause::SourceErased), "and one that arrives after it");
}

#[test]
fn me_9_archive_and_delete_are_never_erase() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "x", vec![], "r");
    let b = archive(&v.view(), &human(11), &r).unwrap();
    v.apply(&human(11), b);
    assert_eq!(presence(&v.view(), &r), Some(PresenceState::Archived));
    assert!(v.view().get(&r).unwrap().body::<RecordBody>().is_some(), "the body stays");
    assert!(read_row(&v.view(), &sees(&[whole()]), &r).is_none());
    let b = restore(&v.view(), &r).unwrap();
    v.apply(&human(12), b);
    assert!(read_row(&v.view(), &sees(&[whole()]), &r).is_some());
    let b = delete(&v.view(), &human(13), &r, DeleteCause::Asked).unwrap();
    v.apply(&human(13), b);
    assert!(admit_way_in(&v.view(), &r, WayIn::RestoreFromBackup).is_ok(), "a deleted row can come back from a backup");
    let (_, b) = erase_begin(&v.view(), &human(14), &r).unwrap();
    v.apply(&human(14), b);
    assert_eq!(admit_way_in(&v.view(), &r, WayIn::RestoreFromBackup).unwrap_err().word, w::ROW_ERASED);
}

#[test]
fn me_10_a_delete_applied_twice_changes_nothing() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "x", vec![], "r");
    let b = delete(&v.view(), &human(20), &r, DeleteCause::Asked).unwrap();
    v.apply(&human(20), b);
    assert!(delete(&v.view(), &human(21), &r, DeleteCause::Asked).unwrap().is_empty());
}

/// ME19 (with `me19_the_erase_walk_reaches_a_chain_of_any_depth_and_names_a_row_two_ways_lead_to_once`): the
/// walk names every row the erase reaches, by every kind of link, and none it does not reach.
#[test]
fn me_11_the_statement_names_every_row_the_erase_reaches_here() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(1), whole(), "Alder");
    let f = entity(&mut v, &human(2), whole(), "Birch");
    let b = edit_document(&v.view(), &note_kind(), &human(3), e, DocumentChange { offset: 0, remove: 0, insert: "notes".into(), source: Source::UserStated, written_from: vec![] }).unwrap();
    v.apply(&human(3), b);
    let (_, c) = claim(&mut v, &human(4), new_claim(e, "test.lives_in", "Kyoto", Source::UserStated, Stake::Ordinary, "c"));
    let b = put_edge(&v.view(), &kind(KIND_EDGE), &human(5), NewEdge { from: f, to: e, relation: Name::new("test.knows"), weight: 1.0, place: whole(), level: 0, written_from: vec![] }).unwrap();
    v.apply(&human(5), b);
    let d = record(&mut v, &agent(6), whole(), "Alder lives in Kyoto", vec![c.clone()], "d");
    let statement = erase_statement(&v.view(), &entity_key(e));
    let why = |k: &RowKey| statement.reach.iter().find(|r| &r.key == k).map(|r| r.why.clone());
    assert_eq!(why(&entity_key(e)), Some(Reach::Asked));
    assert_eq!(why(&c), Some(Reach::PartOf(entity_key(e))));
    assert_eq!(why(&d), Some(Reach::DerivedFrom(c.clone())));
    assert!(statement.reach.iter().any(|r| r.key.table == TABLE_DOCUMENT));
    assert_eq!(statement.reach.len(), 5, "the entity, its edit, its claim, the edge to it, the derived record");
    assert_eq!(why(&entity_key(f)), None);
    erase_fully(&mut v, &entity_key(e), 10);
    for r in &statement.reach {
        assert!(v.view().get(&r.key).is_none(), "{:?} is purged", r.key.table);
    }
    assert!(read_entity(&v.view(), &f).is_some());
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

/// ME16: what was derived from a row is sealed by the same commit that redacts the row or drops it by
/// retention, and a row derived after it is born sealed.
#[test]
fn me_13_a_redaction_and_a_retention_drop_seal_what_was_derived() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "call 555-0100", vec![], "r");
    let d = record(&mut v, &agent(11), whole(), "the number is 555-0100", vec![r.clone()], "d");
    let b = redact(&v.view(), &kind(KIND_RECORD), &human(12), &r, "call [redacted]".into()).unwrap();
    v.apply(&human(12), b);
    assert_eq!(presence(&v.view(), &d), Some(PresenceState::Sealed));
    let (_, body) = read_record(&v.view(), &sees(&[whole()]), RecordId(Id::from_stored(&r.key).unwrap())).unwrap();
    assert_eq!(body.text, "call [redacted]", "the redacted row stays readable");
    let after = record(&mut v, &agent(13), whole(), "later", vec![r.clone()], "after");
    assert_eq!(presence(&v.view(), &after), Some(PresenceState::Sealed));

    let s = record(&mut v, &human(20), whole(), "old log", vec![], "s");
    let ds = record(&mut v, &agent(21), whole(), "from the old log", vec![s.clone()], "ds");
    let b = drop_by_retention(&v.view(), &human(22), &s).unwrap();
    v.apply(&human(22), b);
    assert_eq!(presence(&v.view(), &s), Some(PresenceState::Deleted));
    assert_eq!(presence(&v.view(), &ds), Some(PresenceState::Sealed));
}

#[test]
fn a_source_the_writer_could_not_read_admits_no_one() {
    let mut v = Vault::new();
    let never = record_key(record_id(&KIND_RECORD, b"never written"));
    let d = record(&mut v, &agent(10), whole(), "from nowhere", vec![never], "d");
    assert!(read_row(&v.view(), &sees(&[whole()]), &d).is_none());
}

#[test]
fn a_withheld_row_counts_nowhere_and_gives_no_hint() {
    let mut v = Vault::new();
    let (a, b) = (project("a"), project("b"));
    for n in 0..5 {
        record(&mut v, &human(10 + n), b, "b", vec![], &format!("b{n}"));
    }
    let a1 = record(&mut v, &human(20), a, "a", vec![], "a1");
    let a2 = record(&mut v, &human(21), a, "a", vec![], "a2");
    let only_a = sees(&[a]);
    let got: BTreeSet<RowKey> = read_rows(&v.view(), &only_a, &TABLE_RECORD, &Filter::default(), 2).into_iter().map(|s| s.key).collect();
    assert_eq!(got, BTreeSet::from([a1, a2]), "the cut comes after the narrowing");
    assert_eq!(count_rows(&v.view(), &only_a, &TABLE_RECORD, &Filter::default()), 2);
    let hidden = read_rows(&v.view(), &sees(&[b]), &TABLE_RECORD, &Filter::default(), 1).pop().unwrap().key;
    let never = record_key(record_id(&KIND_RECORD, b"never"));
    assert_eq!(read_row(&v.view(), &only_a, &hidden), read_row(&v.view(), &only_a, &never));
}

#[test]
fn reads_by_kind_place_and_time() {
    let mut v = Vault::new();
    let (a, b) = (project("a"), project("b"));
    record(&mut v, &human(10), a, "1", vec![], "r1");
    record(&mut v, &human(20), b, "2", vec![], "r2");
    record(&mut v, &human(30), a, "3", vec![], "r3");
    let both = sees(&[a, b]);
    let window = Window { from: Some(Moment(15)), until: Some(Moment(35)) };
    assert_eq!(read_by_time(&v.view(), &both, &TABLE_RECORD, window, 0).len(), 2);
    assert_eq!(read_by_time(&v.view(), &sees(&[a]), &TABLE_RECORD, window, 0).len(), 1);
    assert_eq!(read_by_place(&v.view(), &both, &TABLE_RECORD, a, 0).len(), 2);
    assert_eq!(read_by_kind(&v.view(), &both, &kind(KIND_RECORD), 0).len(), 3);
}

#[test]
fn the_plain_search_reads_hits_back_through_the_narrowing() {
    let mut v = Vault::new();
    let (a, b) = (project("a"), project("b"));
    let hb = record(&mut v, &human(10), b, "b", vec![], "hb");
    let a1 = record(&mut v, &human(11), a, "a", vec![], "a1");
    let a2 = record(&mut v, &human(12), a, "a", vec![], "a2");
    let never = record_key(record_id(&KIND_RECORD, b"never"));
    let hits = [hb, a1.clone(), never, a2.clone()].into_iter().map(|row| Hit { row, score: 1.0 }).collect();
    let found: Vec<RowKey> = narrow_hits(&v.view(), &sees(&[a]), hits, 2).into_iter().map(|f| f.hit.row).collect();
    assert_eq!(found, vec![a1.clone(), a2.clone()]);
    let q = Query { words: Some("a".into()), limit: 10, ..Query::default() };
    // With the index kernels merged in, the search answers: the reader who sees only `a` finds the
    // two records of `a`, and a reader who sees only `b` finds none of them.
    let by_index: BTreeSet<RowKey> = plain_search(&v.view(), &sees(&[a]), &q).into_iter().map(|f| f.hit.row).collect();
    assert_eq!(by_index, BTreeSet::from([a1, a2]));
    assert!(plain_search(&v.view(), &sees(&[b]), &q).is_empty(), "a reader of `b` gets no hit for a word only `a` holds");
}

#[test]
fn an_entity_document_is_kept_as_stamped_edits() {
    let mut v = Vault::new();
    let (a, b) = (project("a"), project("b"));
    let e = entity(&mut v, &human(1), a, "Alder");
    let edit = |offset, insert: &str, from: Vec<RowKey>| DocumentChange { offset, remove: 0, insert: insert.into(), source: Source::UserStated, written_from: from };
    let x = edit_document(&v.view(), &note_kind(), &human(2), e, edit(0, "hello", vec![])).unwrap();
    v.apply(&human(2), x);
    assert_eq!(read_document(&v.view(), &sees(&[a]), e).as_deref(), Some("hello"));
    let src = record(&mut v, &human(3), b, "from b", vec![], "src");
    let x = edit_document(&v.view(), &note_kind(), &human(4), e, edit(5, " world", vec![src])).unwrap();
    v.apply(&human(4), x);
    assert_eq!(document_text(&v.view(), e), "hello world");
    assert_eq!(v.view().scan(&TABLE_DOCUMENT, b"").len(), 2, "one row per edit");
    assert_eq!(read_document(&v.view(), &sees(&[a]), e), None, "an edit from b withholds the document");
    assert_eq!(read_document(&v.view(), &sees(&[a, b]), e).as_deref(), Some("hello world"));
}

#[test]
fn an_edges_weight_is_written_in_place() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(1), whole(), "Alder");
    let f = entity(&mut v, &human(2), whole(), "Birch");
    let new = NewEdge { from: e, to: f, relation: Name::new("test.knows"), weight: 0.5, place: whole(), level: 0, written_from: vec![] };
    let b = put_edge(&v.view(), &kind(KIND_EDGE), &human(3), new).unwrap();
    v.apply(&human(3), b);
    let key = edge_key(e, f, &Name::new("test.knows"));
    let b = set_edge_weight(&v.view(), &kind(KIND_EDGE), &human(4), &key, 0.9).unwrap();
    v.apply(&human(4), b);
    assert_eq!(v.view().get(&key).unwrap().body::<EdgeBody>().unwrap().weight, 0.9);
    assert_eq!(set_edge_weight(&v.view(), &kind(KIND_EDGE), &human(5), &key, f32::NAN).unwrap_err().word, w::WEIGHT_NOT_FINITE);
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

#[test]
fn the_kinds_and_words_are_declared_once() {
    let ks = kinds();
    let names: BTreeSet<Name> = ks.iter().map(|k| k.name.clone()).collect();
    assert_eq!(names.len(), ks.len());
    let archive = ks.iter().find(|k| k.name == core_rows::memory::KIND_ARCHIVE_MARK).unwrap();
    assert!(matches!(archive.travel, Travel::StaysOnOneMachine { .. }));
    // What stays on one machine: the archive mark, the record of a sweep (third pass), the rows beside the
    // erase marks by the bare key, the Owner's access log of this machine's acts (PERSONBAND-OWNER-READ), and every
    // index kind but the vector.
    let local = |k: &KindDecl| {
        k.name == archive.name
            || k.name == core_memory::shapes::KIND_ERASE_SWEPT
            || k.name == core_rows::memory::KIND_OWNER_ACCESS
            || k.name == core_memory::shapes::KIND_ERASED_BY_KEY
            || (k.table.is_under(&index::INDEX_PREFIX) && k.table != index::TABLE_VECTOR)
    };
    assert!(ks.iter().all(|k| k.travels() != local(k)));
    let ws = words();
    assert_eq!(ws.iter().collect::<BTreeSet<_>>().len(), ws.len());
    assert!(ws.iter().all(|n| n.first_segment() == "memory"));
}
