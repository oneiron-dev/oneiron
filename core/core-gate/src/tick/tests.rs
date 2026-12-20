//! Tests of the tick's steps one by one. The vault is made with `Gate::open` (start C, in memory);
//! after the first tick has drained what the first commit owes, the test's own kinds and jobs are
//! laid beside the core's (the core's own declaration with a test job, which no pack could
//! declare under the `gate.` prefix). The rows a step needs are written through
//! `commit::commit_at` with the lower crates' own moves. The joined tests, with acts called
//! through `Gate::call`, are in `joined.rs`.

use super::due::{CoreMove, jobs_here};
use super::markers::{MARKERS, index_one, vector_one};
use super::*;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::{CallId, Ports};
use core_checkin::{Act, AskId, AskRow, AskState, AskTo, Mode, ProofWanted, Reply, SettledBy, Settlement, Silence, Undo};
use core_base::fingerprint::Purpose;
use core_decls::grant::HolderKind;
use core_grant::Reach;
use core_machine::MachineId;
use core_memory::index::{Embedder, WORK_INDEX_OWED, WORK_VECTOR, encode_row_key, vector_key};
use core_people::{PersonId, PersonKind};
use core_run::{TryRef, TryState, WaitFor};
use core_decls::schedule::{JobDecl, When};
use core_schedule::{Arming, DueItem, DueKey, DueRow, InForce};
use core_rows::store::{Draft, Indexed, KindDecl, RowKey, Shape, View};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const P: Purpose = Purpose::new("test.g7_tick");

const TRIAL_JOB: Name = Name::new("gate.trial_tick_job");
/// A job that may be taken again and whose move always fails.
const TRIAL_RETRIED: Name = Name::new("gate.trial_retried_job");
const TRIAL_FAILS: Name = Name::new("gate.trial_fails");
/// One row per occurrence a firing served, its body the number of firings (the test's counter).
const KIND_RAN: Name = Name::new("gate.trial_ran");
/// A row a parked try waits for.
const KIND_NOTE: Name = Name::new("gate.trial_note");
/// A record kind whose text gets a vector.
const KIND_MEMO: Name = Name::new("gate.trial_memo");

fn id(text: &str) -> Id {
    Id::of(P, &[text.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("world"))
}

fn ada() -> Holder {
    Holder { kind: HolderKind::Person, id: id("ada") }
}

fn times(at: u64) -> Times {
    Times { recording: Moment(at), authority: Moment(at) }
}

/// The core's own declaration as `open` takes it, with the test's jobs and kinds.
fn test_tables() -> core_pack::Tables {
    test_tables_with(&[])
}

fn test_tables_with(more: &[KindDecl]) -> core_pack::Tables {
    let mut d = crate::tables::core_decl().expect("the core's own declaration");
    d.kinds.extend(more.iter().cloned());
    d.jobs.push(JobDecl::new(TRIAL_JOB, When::Every { period_ms: 100 }));
    d.jobs.push(JobDecl::new(TRIAL_RETRIED, When::Every { period_ms: 10_000 }).may_be_taken_again());
    d.kinds.push(KindDecl::new(KIND_RAN, KIND_RAN, Shape::Table));
    d.kinds.push(KindDecl::new(KIND_NOTE, KIND_NOTE, Shape::Table));
    let mut memo = KindDecl::new(KIND_MEMO, core_rows::memory::TABLE_RECORD, Shape::Record);
    memo.indexed = Indexed { words: true, vector: true, graph: false };
    d.kinds.push(memo);
    crate::tables::put_together(&d, &[]).expect("the trial tables put together")
}

/// Start C in memory. Its first tick drains the first commit's own markers under the build's
/// tables (the rebuild it owes would otherwise put them back); then the test's tables are laid on
/// and handed to the Store, and a second tick resyncs the feed reader past the cut that a change
/// of the kinds known makes (store-20). `joined: false` makes the copy one that has not joined.
fn gate_with(joined: bool) -> Gate {
    let args = OpenArgs {
        store: StoreAt::InMemory,
        keystore: core_secret::Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::NoRootYet,
        first_person: "Ada".into(),
        times: times(0),
    };
    let mut g = Gate::open(args).unwrap_or_else(|r| panic!("start C opens: {r}"));
    quiet(&tick_with(&mut g, times(0), TickBudget::default(), TRIAL_JOBS));
    let tables = test_tables();
    commit::set_kinds(&mut g, &tables.kinds).expect("the test's kinds are handed to the Store");
    g.tables = Arc::new(tables);
    let resync = tick_with(&mut g, times(0), TickBudget::default(), TRIAL_JOBS);
    assert!(resync.refused.iter().all(|r| r.word == core_rows::store::words::FEED_GAP), "{:?}", resync.refused);
    g.copy.joined = joined;
    g
}

fn gate() -> Gate {
    gate_with(true)
}

/// This copy's storage id: a due row armed with it is the copy's own (not the image's).
fn own(g: &Gate) -> Id {
    g.copy.storage
}

/// The test's own writes: one commit by a person, through the commit door.
fn write(g: &mut Gate, batch: Batch, at: u64) {
    let header = ActHeader {
        call: CallId(id(&format!("write {}", g.seq()))),
        verb: Name::new("gate.trial_write"),
        actor: ada(),
        for_whom: ada(),
        place: place(),
        under: Vec::new(),
        origin: Origin::Host,
        proved: None,
    };
    let plan = CommitPlan {
        header,
        end: ReceiptEnd::Applied,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    commit::commit_at(g, plan, times(at)).expect("the test's rows land");
}

/// The test's core job: one more firing counted on the row of the occurrence it serves.
pub(super) fn trial_move(g: &mut Gate, item: &DueItem, _times: Times) -> Result<CoreMove, Refusal> {
    let key = RowKey::new(KIND_RAN, item.occurrence.0.to_be_bytes().to_vec());
    let n = g.store.snapshot().get(&key).and_then(|r| r.read::<u32>()).unwrap_or(0);
    Ok(CoreMove::batch(Batch::new().put(Draft::of(key, KIND_RAN, item.place, &(n + 1)))))
}

fn trial_fails(_g: &mut Gate, _item: &DueItem, _times: Times) -> Result<CoreMove, Refusal> {
    Err(Refusal::new(TRIAL_FAILS, "the test's job fails every time"))
}

const TRIAL_JOBS: &[CoreJob] = &[
    CoreJob { job: TRIAL_JOB, what: "the test's job: one row per firing, keyed by the occurrence", declare: None, taken_again: false, run: trial_move },
    CoreJob { job: TRIAL_RETRIED, what: "the test's job that may be taken again: it fails", declare: None, taken_again: false, run: trial_fails },
];

fn tick(g: &mut Gate, at: u64) -> TickReport {
    tick_with(g, times(at), TickBudget::default(), TRIAL_JOBS)
}

fn quiet(report: &TickReport) {
    assert!(report.refused.is_empty(), "the tick refused: {:?}", report.refused);
}

/// The test's job armed by the core, about `subject`, on the copy `armed_on`.
fn arm_trial(g: &mut Gate, at: u64, subject: Option<Id>, armed_on: Id) {
    arm_job(g, TRIAL_JOB, at, subject, armed_on);
}

fn arm_job(g: &mut Gate, job: Name, at: u64, subject: Option<Id>, armed_on: Id) {
    let job = g.tables.jobs.get(&job).expect("the test's job is declared").clone();
    let arming = Arming { now: Moment(at), place: place(), this_copy: armed_on, armed_by: None };
    let batch = core_schedule::arm(&g.store.snapshot(), &job, subject, None, &InForce::new(), &arming).expect("armed");
    write(g, batch, at);
}

fn due_row(g: &Gate, subject: Option<Id>) -> DueRow {
    g.store
        .snapshot()
        .get(&DueKey::new(TRIAL_JOB, subject).row_key())
        .and_then(|r| DueRow::from_row(&r))
        .expect("the due row is there")
}

/// The firings counted so far: (occurrence, how many times it ran).
fn firings(g: &Gate) -> Vec<(u64, u32)> {
    g.store
        .snapshot()
        .scan(&KIND_RAN, &[])
        .into_iter()
        .map(|(k, r)| (u64::from_be_bytes(k[..8].try_into().expect("8 bytes")), r.read::<u32>().expect("a count")))
        .collect()
}

fn index_marker(g: &mut Gate, row: &str, at: u64) {
    let key = RowKey::new(KIND_NOTE, row.as_bytes().to_vec());
    write(g, Batch::new().owe(WORK_INDEX_OWED, encode_row_key(&key)), at);
}

// ---------------------------------------------------------------------------------------------
// The order and the tables
// ---------------------------------------------------------------------------------------------

#[test]
fn the_steps_run_in_the_designs_order() {
    let names: Vec<&str> = STEPS.iter().map(|s| s.name).collect();
    assert_eq!(names, ["joined", "markers", "hear", "due", "pack_work", "waits", "lapsed", "settle", "lapse", "lend_cutoff", "store", "next_wake"]);
}

/// The markers of the workspace that this tick does not drain at all, each with why. Since J2
/// every marker has a drain; what a drain cannot finish (a lend's clean-up owed) is in `NOTES-J2.md`.
const NOT_DRAINED: &[(Name, &str)] = &[];

#[test]
fn every_marker_of_the_workspace_is_drained_or_named_as_not_drained() {
    let workspace = [
        core_run::WORK_ASK_STOP,
        core_checkin::WORK_SETTLED,
        core_checkin::WORK_NOTICE,
        core_schedule::WORK_NOTICE_FIRING_REFUSED,
        core_secret::custody::WORK_LEND_CLEANUP,
        core_replica::copies::WORK_INDEX_OWED,
        core_replica::copies::WORK_MADE_CURRENT,
        core_pack::catalogue::WORK_REBUILD_VERB_TABLE,
        core_replica::WORK_INDEX_ARRIVAL,
        core_vault::log::WORK_RETRY_HELD,
        core_memory::index::WORK_VECTOR,
        core_memory::index::WORK_INDEX_OWED,
        core_memory::words::WORK_ERASE_PURGE,
        core_memory::words::WORK_ERASE_SWEEP,
        core_memory::words::WORK_ERASE_CARRY,
        crate::kinds::WORK_INTENT_OPEN,
    ];
    for work in &workspace {
        let drained = MARKERS.iter().filter(|m| &m.work == work).count() + usize::from(*work == core_replica::copies::WORK_MADE_CURRENT);
        let named = NOT_DRAINED.iter().filter(|(w, _)| w == work).count();
        assert_eq!(drained + named, 1, "{work} is drained once or named once as not drained");
    }
    assert!(MARKERS.iter().all(|m| !m.what.is_empty()));
    assert!(CORE_JOBS.iter().all(|j| !j.what.is_empty()));
}

#[test]
fn every_job_the_core_declares_has_a_move_and_every_move_a_declaration() {
    let core = crate::tables::core_declaration(&core_pack::declaration_part().verbs);
    for job in &core.jobs {
        assert!(CORE_JOBS.iter().any(|c| c.job == job.name), "the core job {} has a move", job.name);
    }
    for c in CORE_JOBS {
        let declared = core.jobs.iter().any(|j| j.name == c.job);
        assert!(declared != c.declare.is_some(), "{} is declared once: by the core or by the tick's table", c.job);
        assert!(c.taken_again, "{}: every core job may be taken again (C12, step 3 1.14)", c.job);
    }
    // Laid over the tables, every core job is "may be taken again" for the tick.
    let g = gate();
    let jobs = jobs_here(&g, CORE_JOBS);
    for c in CORE_JOBS {
        assert!(jobs.get(&c.job).expect("the job may run here").may_be_taken_again, "{}", c.job);
    }
}

// ---------------------------------------------------------------------------------------------
// Step 2: markers
// ---------------------------------------------------------------------------------------------

struct Fixed;
impl Embedder for Fixed {
    fn embed(&self, _text: &str) -> Option<Vec<f32>> {
        Some(vec![0.6, 0.8])
    }
}

struct FixedBody(core_pack_api::Pin);

impl core_pack_api::CompiledBody for FixedBody {
    fn pin(&self) -> core_pack_api::Pin {
        self.0.clone()
    }

    fn call(
        &self,
        _name: &Name,
        _cx: &core_pack_api::ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn core_pack_api::CoreCalls,
    ) -> Result<core_pack_api::Answer, Refusal> {
        Err(Refusal::new(Name::new("standin.unused"), "unused"))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &core_pack_api::ActContext,
        _view: &dyn View,
        _point: &core_pack_api::HookPoint,
    ) -> Result<Vec<core_pack_api::HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct FixedPort;

impl crate::host::model_channel::ModelPort for FixedPort {
    fn accept(&self, _generation: Id, bytes: &[u8]) -> Option<Vec<u8>> {
        Some(bytes.to_vec())
    }
}

fn bind_fixed_embedder(g: &mut Gate, at: u64) -> Arc<dyn Embedder + Send + Sync> {
    if g.folded.vault.vault().is_none() {
        g.root(Start::OwnersKey, times(at)).expect("root test vault");
    }
    let vault = g.folded.vault.vault().expect("rooted vault").0;
    let embedder: Arc<dyn Embedder + Send + Sync> = Arc::new(Fixed);
    g.ports.embedder = Some(embedder.clone());
    let pack = Name::new("standin.tick_fixed_embedder");
    let pin = core_pack_api::Pin {
        name: pack.clone(),
        version: core_pack_api::Version::new(1, 0, 0),
        hash: core_pack_api::ContentHash::of(b"tick-fixed-embedder"),
    };
    let body: Arc<dyn core_pack_api::CompiledBody + Send + Sync> =
        Arc::new(FixedBody(pin.clone()));
    let transport = crate::host::model_channel::Transport::Runtime(Arc::new(FixedPort));
    let session_transport = transport.clone();
    let generation = id("fixed-embedder-gen");
    let link = crate::host::model_channel::Link {
        path: crate::host::model_channel::ModelPath {
            call: core_pack_api::PortCall::new(crate::tables::ports::EMBEDDER, WORK_VECTOR)
                .filled_by(pack),
            entry: Name::new("standin.embed"),
            pin,
            body,
            transport,
            outside: Vec::new(),
        },
        expected: crate::host::model_channel::ChannelKind::InProcess,
        attest: Some(Arc::new(move || {
            Some(crate::host::model_channel::Session {
                vault,
                generation,
                kind: crate::host::model_channel::ChannelKind::InProcess,
                transport: session_transport.clone(),
            })
        })),
    };
    assert!(g.bind_index_embedder(embedder.clone(), link));
    embedder
}

/// A record of the vectored kind, written by Memory's own move: its batch owes `memory.index.vector`.
fn memo(g: &mut Gate, at: u64) -> RowKey {
    let kind = g.tables.kinds.get(&KIND_MEMO).expect("declared").clone();
    let cx = core_rows::memory::WriteContext {
        writer: core_rows::memory::Writer { id: ada().id, class: core_rows::memory::WriterClass::Human },
        at: Moment(at),
    };
    let new = core_rows::memory::NewRecord {
        place: place(),
        text: "the boiler was serviced in March".to_string(),
        fields: BTreeMap::new(),
        source: core_rows::memory::Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: b"trial origin 1".to_vec(),
    };
    let (rid, batch) = core_memory::put_record(&g.store.snapshot(), &kind, &cx, new).expect("a record");
    write(g, batch, at);
    core_rows::memory::record_key(rid)
}

#[test]
fn a_vector_marker_with_an_embedder_is_filled_and_cleared_in_one_commit() {
    let mut g = gate();
    let row = memo(&mut g, 1);
    assert_eq!(g.store.markers(&WORK_VECTOR).len(), 1, "the record's commit owes its vector");
    let _embedder = bind_fixed_embedder(&mut g, 1);
    let report = tick(&mut g, 2);
    quiet(&report);
    assert!(g.store.markers(&WORK_VECTOR).is_empty(), "the marker was cleared");
    let vector = g.store.snapshot().get(&vector_key(&encode_row_key(&row))).expect("the vector entry was written");
    let receipt = report.receipts.iter().find(|r| r.verb == WORK_VECTOR).expect("the drain's receipt");
    assert_eq!(vector.stamp.basis, receipt.id.0, "the vector and the clear are one commit");
    assert!(report.drained >= 1);
}

#[test]
fn a_vector_marker_with_no_embedder_stays() {
    let mut g = gate();
    let row = memo(&mut g, 1);
    let before = g.store.markers(&WORK_VECTOR);
    let report = tick(&mut g, 2);
    quiet(&report);
    assert_eq!(g.store.markers(&WORK_VECTOR), before, "the same marker, the same token");
    assert!(g.store.snapshot().get(&vector_key(&encode_row_key(&row))).is_none());
    assert!(!report.receipts.iter().any(|r| r.verb == WORK_VECTOR));
}

#[test]
fn st_3_a_marker_rewritten_between_the_read_and_the_commit_is_not_cleared_by_the_old_token() {
    let mut g = gate();
    index_marker(&mut g, "a", 1);
    let taken: Marker = g.store.markers(&WORK_INDEX_OWED).remove(0);
    // The same work owed again before the drain commits: a new token.
    index_marker(&mut g, "a", 2);
    let now = g.store.markers(&WORK_INDEX_OWED);
    assert_eq!(now.len(), 1);
    assert_ne!(now[0].token, taken.token);
    let seq = g.seq();
    let refused = index_one(&mut g, &taken, times(3)).expect_err("the old token clears nothing");
    assert_eq!(refused.word, core_rows::store::words::MARKER_NOT_YOURS);
    assert_eq!(g.seq(), seq, "nothing of the drain landed");
    assert_eq!(g.store.markers(&WORK_INDEX_OWED), now, "the new marker is left for the next tick");
    // The next tick takes the new one.
    let report = tick(&mut g, 4);
    quiet(&report);
    assert!(g.store.markers(&WORK_INDEX_OWED).is_empty());
    // And a vector marker the same way.
    let embedder = bind_fixed_embedder(&mut g, 5);
    let row = memo(&mut g, 5);
    let taken = g.store.markers(&WORK_VECTOR).remove(0);
    write(&mut g, Batch::new().owe(WORK_VECTOR, encode_row_key(&row)), 6);
    let refused = vector_one(&mut g, &taken, embedder.as_ref(), times(7))
        .expect_err("the old token clears nothing");
    assert_eq!(refused.word, core_rows::store::words::MARKER_NOT_YOURS);
    assert_eq!(g.store.markers(&WORK_VECTOR).len(), 1);
}

/// An ask as Check-in stores it, settled as given.
fn ask_row(ask: AskId, state: AskState, reply: Option<Reply>) -> AskRow {
    AskRow {
        id: ask,
        state,
        act: Act {
            held_act: id("held act"),
            effect: id("effect"),
            class: core_checkin::classes::REVERSIBLE_WORK,
            reaches: BTreeSet::new(),
            undo: Undo::Undoable,
            reach: Reach::At(place()),
            place: place(),
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        },
        asker: PersonId(id("bob")),
        asker_kind: PersonKind::Human,
        never_answers: BTreeSet::new(),
        run: None,
        fork: None,
        pack: None,
        slot: None,
        to: AskTo::Ladder,
        proof: ProofWanted { answer: None, quorum: None, window_ms: None },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        rungs: Vec::new(),
        skipped: Vec::new(),
        rung: 0,
        rung_ends: None,
        cutoff: None,
        window_ends: None,
        window_passed: false,
        objections: BTreeSet::new(),
        votes: BTreeMap::new(),
        settlement: reply.map(|reply| Settlement {
            reply,
            by: vec![PersonId(ada().id)],
            proof: None,
            how: SettledBy::Answer,
            effect: id("effect"),
            at: Moment(1),
        }),
        bound_to: None,
        closed: None,
        decides_on: id("machine"),
        opened_at: Moment(0),
    }
}

fn settled(g: &mut Gate, ask: AskId, state: AskState, reply: Option<Reply>, at: u64) {
    let row = ask_row(ask, state, reply);
    let batch = Batch::new()
        .put(Draft::of(core_checkin::ask_key(ask), core_checkin::KIND_ASK, place(), &row))
        .owe(core_checkin::WORK_SETTLED, ask.0.to_stored().to_vec());
    write(g, batch, at);
}

/// The joined path of a settled ask is in `joined.rs`; here the rows alone: an ask that still
/// waits keeps its marker, calls nothing and writes nothing.
/// Old-fix property GA18, the half "spends no approval while it waits": a waiting ask is neither
/// answered nor refused by the tick, and its act is not called.
#[test]
fn an_ask_that_still_waits_keeps_its_marker_and_calls_nothing() {
    let mut g = gate();
    settled(&mut g, AskId(id("still open")), AskState::Open, None, 1);
    let before = g.store.markers(&core_checkin::WORK_SETTLED);
    let report = tick(&mut g, 2);
    quiet(&report);
    assert_eq!(g.store.markers(&core_checkin::WORK_SETTLED), before, "the same marker, the same token");
    assert!(!report.receipts.iter().any(|r| r.verb == core_checkin::WORK_SETTLED));
    assert_eq!(report.drained, 0);
}

#[test]
fn the_join_landing_puts_the_copy_state_on_the_gate_and_the_images_work_starts() {
    let mut g = gate_with(false);
    arm_trial(&mut g, 0, None, id("the image's copy"));
    let report = tick(&mut g, 10);
    quiet(&report);
    assert!(firings(&g).is_empty(), "the image's row waits for the join");
    // Replica's row of this copy, now joined, with its marker (as `join_on_owners_word` writes them;
    // the key of the row is private to Replica's copies: `replica.copy_state`, "copy").
    let row = core_replica::copies::rows::CopyStateRow {
        storage: own(&g),
        joined: true,
        image_of: id("the image's copy"),
        brought_back: id("record"),
        enrolment: None,
        joined_by: None,
    };
    let key = RowKey::new(core_replica::copies::rows::TABLE_COPY_STATE, b"copy".to_vec());
    let batch = Batch::new()
        .put(Draft::of(key, core_replica::copies::rows::KIND_COPY_STATE, core_replica::copies::rows::copies_place(), &row))
        .owe(core_replica::copies::WORK_MADE_CURRENT, own(&g).to_stored().to_vec());
    write(&mut g, batch, 11);
    let report = tick(&mut g, 20);
    quiet(&report);
    assert!(g.copy.joined, "step 1 read the join from Replica's row");
    assert!(g.store.markers(&core_replica::copies::WORK_MADE_CURRENT).is_empty());
    assert_eq!(firings(&g), vec![(0, 1)], "queued work starts on join, in the same tick");
}

// ---------------------------------------------------------------------------------------------
// Step 3: what is due
// ---------------------------------------------------------------------------------------------

#[test]
fn sc_6_a_due_core_job_runs_once_as_a_run_and_has_a_next_due_time() {
    let mut g = gate();
    let copy = own(&g);
    arm_trial(&mut g, 0, None, copy);
    assert_eq!(due_row(&g, None).due_at(), Moment(0));
    let report = tick(&mut g, 10);
    quiet(&report);
    assert_eq!(firings(&g), vec![(0, 1)], "one firing, of the occurrence at 0");
    let row = due_row(&g, None);
    assert_eq!(row.started_at(), None, "finished: the start marker is gone");
    assert_eq!(row.finished_at(), Some(Moment(10)));
    assert_eq!(row.next_due(), Moment(100), "SC-2: counts on along its grid");
    assert!(core_schedule::index_faults(&g.store.snapshot()).is_empty(), "SC-1");
    // SC-6: the firing was claimed as a Run, and its work ended done.
    let key = DueKey::new(TRIAL_JOB, None);
    let work = core_run::read_work(&g.store.snapshot(), core_run::work_of_occurrence(&key, Moment(0))).expect("the work of the occurrence at 0");
    assert_eq!(work.outcome(), Some(&core_run::WorkOutcome::Done));
    assert!(core_run::read_work(&g.store.snapshot(), core_run::work_of_occurrence(&key, Moment(100))).is_none(), "the next occurrence is new work, not yet made");
    // SC-8: not before its due time.
    let report = tick(&mut g, 50);
    quiet(&report);
    assert_eq!(firings(&g), vec![(0, 1)]);
    assert_eq!(report.next_wake, Some(Moment(100)), "the host may sleep until the next occurrence");
    // The next occurrence, once.
    tick(&mut g, 100);
    assert_eq!(firings(&g), vec![(0, 1), (100, 1)]);
    assert_eq!(due_row(&g, None).next_due(), Moment(200));
}

#[test]
fn sc_2_a_repeating_job_that_missed_five_periods_runs_once() {
    let mut g = gate();
    let copy = own(&g);
    arm_trial(&mut g, 0, None, copy);
    // Down from 0 to 550: the occurrences 0, 100, 200, 300, 400 and 500 were missed.
    let report = tick(&mut g, 550);
    quiet(&report);
    assert_eq!(firings(&g), vec![(0, 1)], "it runs once, whatever it missed");
    assert_eq!(due_row(&g, None).next_due(), Moment(600), "then counts on from now along its grid");
    let report = tick(&mut g, 560);
    quiet(&report);
    assert_eq!(firings(&g), vec![(0, 1)], "and does not run again before 600");
}

#[test]
fn ga_10_on_a_copy_that_has_not_joined_a_due_row_of_the_image_is_not_claimed_and_index_work_drains() {
    let mut g = gate_with(false);
    // A due row that came with the image (armed on the image's copy), and one this copy armed itself.
    arm_trial(&mut g, 0, None, id("the image's copy"));
    let own_row = Some(id("the join's own work"));
    let copy = own(&g);
    arm_trial(&mut g, 0, own_row, copy);
    index_marker(&mut g, "a", 1);
    let report = tick(&mut g, 10);
    quiet(&report);
    let image_row = due_row(&g, None);
    assert_eq!(image_row.started_at(), None, "no start marker on the image's row");
    assert_eq!(image_row.finished_at(), None, "and it did not run");
    assert_eq!(image_row.next_due(), Moment(0), "it waits, still due, until the copy joins");
    assert_eq!(due_row(&g, own_row).finished_at(), Some(Moment(10)), "the copy's own row ran (schedule-3)");
    assert_eq!(firings(&g), vec![(0, 1)], "one firing: the copy's own");
    let key = DueKey::new(TRIAL_JOB, None);
    assert!(core_run::read_work(&g.store.snapshot(), core_run::work_of_occurrence(&key, Moment(0))).is_none(), "no work claimed");
    assert!(g.store.markers(&WORK_INDEX_OWED).is_empty(), "the copy's own index work drained");
    // Once it has joined, the image's row runs.
    g.copy.joined = true;
    tick(&mut g, 20);
    assert_eq!(due_row(&g, None).finished_at(), Some(Moment(20)));
}

#[test]
fn a_core_job_with_no_move_fails_its_try_and_the_occurrence_ends_without_a_back_off() {
    let mut g = gate();
    let copy = own(&g);
    arm_trial(&mut g, 0, None, copy);
    // The tick's real table has no move for the test's job.
    let report = tick_with(&mut g, times(10), TickBudget::default(), CORE_JOBS);
    assert!(report.refused.iter().any(|r| r.word == words::NO_CORE_MOVE), "{:?}", report.refused);
    let row = due_row(&g, None);
    assert_eq!(row.started_at(), None, "the start marker was answered");
    // A job not taken again: Run's rule ends the occurrence (schedule-10), and the job counts on.
    assert_eq!(row.next_due(), Moment(100));
    let report = tick_with(&mut g, times(20), TickBudget::default(), CORE_JOBS);
    assert!(report.refused.is_empty(), "nothing fires again before its next occurrence: {:?}", report.refused);
}

#[test]
fn sc_9_a_job_taken_again_backs_off_and_its_next_firing_is_the_same_works_next_try() {
    let mut g = gate();
    let copy = own(&g);
    arm_job(&mut g, TRIAL_RETRIED, 0, None, copy);
    let key = DueKey::new(TRIAL_RETRIED, None);
    let report = tick(&mut g, 10);
    assert_eq!(report.refused.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), vec![TRIAL_FAILS]);
    let row = g.store.snapshot().get(&key.row_key()).and_then(|r| DueRow::from_row(&r)).expect("the row stays");
    assert_eq!(row.failures(), 1, "one failure");
    assert_eq!(row.next_due(), Moment(0), "the occurrence is kept: the grid never moves");
    let again = row.due_at();
    assert!(again > Moment(10), "SC-9: due later by the back-off, never at once");
    // Before the back-off ends, nothing fires: no loop.
    let report = tick(&mut g, again.0 - 1);
    quiet(&report);
    // At its end the Schedule fires the same occurrence; Run makes it the next try of the same work.
    let report = tick(&mut g, again.0);
    assert_eq!(report.refused.len(), 1, "{:?}", report.refused);
    let work = core_run::read_work(&g.store.snapshot(), core_run::work_of_occurrence(&key, Moment(0))).expect("one work");
    assert_eq!(work.tries(), 2, "schedule-10 by Run's rule: the Schedule says when, the Run says whether");
    assert_eq!(work.outcome(), None, "still open: the core may try again");
    let row = g.store.snapshot().get(&key.row_key()).and_then(|r| DueRow::from_row(&r)).expect("the row stays");
    assert_eq!(row.failures(), 2);
    assert!(row.due_at() > again, "and backs off again");
}

// ---------------------------------------------------------------------------------------------
// Step 4: waits that wake
// ---------------------------------------------------------------------------------------------

#[test]
fn rn_8_a_parked_try_wakes_once_when_its_row_is_in_the_feed() {
    let mut g = gate();
    let kinds = g.tables.clone();
    commit::set_kinds(&mut g, &kinds.kinds).expect("the table of kinds");
    // The first tick puts the Gate's reader in the feed.
    let report = tick(&mut g, 1);
    quiet(&report);
    assert!(g.store.cursor(super::waits::FEED_READER).is_some(), "the reader has a place");
    // A try of this machine parked on a row, through Run's own moves.
    let here = super::due::run_here(&g, Moment(2));
    let holder = core_run::Holder::worker(MachineId(g.machine), id("worker"), g.boot);
    let note = RowKey::new(KIND_NOTE, b"the answer".to_vec());
    let new = core_run::NewWork {
        work: core_run::WorkId(id("work")),
        kind: core_run::WorkKind::new(Name::new("gate.trial_work")),
        place: place(),
        paid: false,
        named: BTreeSet::from([MachineId(g.machine)]),
        root: None,
        started_under: core_run::StartedUnder { act: id("act"), grant: None },
        parent: None,
    };
    let (try_id, batch) = core_run::enqueue(&g.store.snapshot(), &here, new, 1_000_000).expect("enqueued");
    write(&mut g, batch, 2);
    let batch = core_run::claim_under_grant(&g.store.snapshot(), &here, try_id, holder, 1_000_000, true, None).expect("claimed");
    write(&mut g, batch, 2);
    let fence = core_run::read_try(&g.store.snapshot(), try_id).expect("the try").fence();
    let at = TryRef { try_id, fence };
    let core_run::Started::Running(batch) = core_run::start(&g.store.snapshot(), &here, at, &holder, true, None).expect("started")
    else {
        panic!("the Grant is live")
    };
    write(&mut g, batch, 2);
    let batch = core_run::park(&g.store.snapshot(), &here, at, WaitFor::Row(note.clone())).expect("parked");
    write(&mut g, batch, 2);
    // A tick with no signal wakes nothing.
    let report = tick(&mut g, 3);
    quiet(&report);
    assert_eq!(core_run::read_try(&g.store.snapshot(), try_id).expect("the try").state(), TryState::Parked);
    // The row it waits for changes: the next tick wakes it, once.
    write(&mut g, Batch::new().put(Draft::of(note.clone(), KIND_NOTE, place(), &1u8)), 4);
    let report = tick(&mut g, 5);
    quiet(&report);
    assert_eq!(core_run::read_try(&g.store.snapshot(), try_id).expect("the try").state(), TryState::Running);
    assert_eq!(report.drained, 1);
    let report = tick(&mut g, 6);
    quiet(&report);
    assert_eq!(report.drained, 0, "a wait wakes once");
}

/// Row m3-notes-reads-flat-in-old-vault: a waits reader left far behind (many commits between two ticks) says
/// more is owed until it has read them all, and then stops: its own acknowledgements do not keep it ticking.
#[test]
fn a_waits_reader_behind_a_backlog_says_more_until_it_is_through_and_then_rests() {
    let mut g = gate();
    let kinds = g.tables.clone();
    commit::set_kinds(&mut g, &kinds.kinds).expect("the table of kinds");
    quiet(&tick(&mut g, 1));
    assert!(g.store.cursor(super::waits::FEED_READER).is_some(), "the reader has a place");
    // Commits of 64 notes each, past two pages of entries.
    let backlog = (2 * super::waits::FEED_PAGE / 64 + 1) as u64;
    for n in 0..backlog {
        let batch = (0..64).fold(Batch::new(), |b, k| b.put(Draft::of(RowKey::new(KIND_NOTE, format!("backlog {n} {k}").into_bytes()), KIND_NOTE, place(), &1u8)));
        write(&mut g, batch, 2);
    }
    let mut ticks = 0;
    loop {
        let report = tick(&mut g, 3 + ticks);
        quiet(&report);
        ticks += 1;
        if !report.more {
            break;
        }
        assert!(ticks <= backlog, "each tick reads at least one commit of the backlog: the reader does not spin");
    }
    assert!(ticks >= 2, "a backlog past one page is owed at once: {ticks} tick(s)");
    // At rest: the next ticks owe nothing and land nothing of their own.
    let report = tick(&mut g, 100);
    quiet(&report);
    let seq = g.seq();
    let report = tick(&mut g, 101);
    quiet(&report);
    assert!(!report.more, "a reader through the feed owes no more");
    assert_eq!(g.seq(), seq, "a tick at rest lands no commit");
}

/// Row m3-notes-reads-flat-in-old-vault: a wait whose row changes in the LAST commit of a backlog the reader reads over
/// several ticks wakes once, by the tick whose page holds that change, and no later tick wakes it again.
#[test]
fn a_wait_whose_row_changes_at_the_end_of_a_backlog_wakes_once() {
    let mut g = gate();
    let kinds = g.tables.clone();
    commit::set_kinds(&mut g, &kinds.kinds).expect("the table of kinds");
    quiet(&tick(&mut g, 1));
    // A try of this machine parked on a row, through Run's own moves (as in rn_8).
    let here = super::due::run_here(&g, Moment(2));
    let holder = core_run::Holder::worker(MachineId(g.machine), id("worker"), g.boot);
    let note = RowKey::new(KIND_NOTE, b"the answer at the end".to_vec());
    let new = core_run::NewWork {
        work: core_run::WorkId(id("work at the end")),
        kind: core_run::WorkKind::new(Name::new("gate.trial_work")),
        place: place(),
        paid: false,
        named: BTreeSet::from([MachineId(g.machine)]),
        root: None,
        started_under: core_run::StartedUnder { act: id("act"), grant: None },
        parent: None,
    };
    let (try_id, batch) = core_run::enqueue(&g.store.snapshot(), &here, new, 1_000_000).expect("enqueued");
    write(&mut g, batch, 2);
    let batch = core_run::claim_under_grant(&g.store.snapshot(), &here, try_id, holder, 1_000_000, true, None).expect("claimed");
    write(&mut g, batch, 2);
    let fence = core_run::read_try(&g.store.snapshot(), try_id).expect("the try").fence();
    let at = TryRef { try_id, fence };
    let core_run::Started::Running(batch) = core_run::start(&g.store.snapshot(), &here, at, &holder, true, None).expect("started")
    else {
        panic!("the Grant is live")
    };
    write(&mut g, batch, 2);
    let batch = core_run::park(&g.store.snapshot(), &here, at, WaitFor::Row(note.clone())).expect("parked");
    write(&mut g, batch, 2);
    quiet(&tick(&mut g, 3));
    // A backlog past two pages of entries; the row the try waits for is written in its last commit.
    let backlog = (2 * super::waits::FEED_PAGE / 64 + 1) as u64;
    for n in 0..backlog {
        let mut batch = (0..64).fold(Batch::new(), |b, k| b.put(Draft::of(RowKey::new(KIND_NOTE, format!("backlog {n} {k}").into_bytes()), KIND_NOTE, place(), &1u8)));
        if n + 1 == backlog {
            batch = batch.put(Draft::of(note.clone(), KIND_NOTE, place(), &1u8));
        }
        write(&mut g, batch, 4);
    }
    let mut ticks = 0;
    let mut woke = 0;
    loop {
        let report = tick(&mut g, 5 + ticks);
        quiet(&report);
        ticks += 1;
        woke += report.drained;
        if !report.more {
            break;
        }
        assert!(ticks <= backlog, "each tick reads at least one commit of the backlog: the reader does not spin");
        assert_eq!(woke, 0, "the change is in the last commit: no page before the last wakes the wait");
    }
    assert!(ticks >= 2, "a backlog past one page is read over several ticks: {ticks} tick(s)");
    assert_eq!(woke, 1, "the wait in the last entries wakes once");
    assert_eq!(core_run::read_try(&g.store.snapshot(), try_id).expect("the try").state(), TryState::Running);
    let report = tick(&mut g, 100);
    quiet(&report);
    assert_eq!(report.drained, 0, "a wait wakes once");
}

#[test]
fn st_8_after_a_change_of_the_kinds_known_the_reader_resyncs() {
    let mut g = gate();
    tick(&mut g, 1);
    let cursor = g.store.cursor(super::waits::FEED_READER).expect("a place");
    // Card T8 (the condition changed; the name is kept): a table of kinds that makes a kind known
    // moves no reader. The Gate's reader stays at its place and is told no gap.
    let extra = Name::new("gate.trial_extra");
    let kinds = test_tables_with(&[KindDecl::new(extra.clone(), extra, Shape::Table)]);
    commit::set_kinds(&mut g, &kinds.kinds).expect("the table of kinds");
    let report = tick(&mut g, 2);
    assert!(!report.refused.iter().any(|r| r.word == core_rows::store::words::FEED_GAP), "no gap: {:?}", report.refused);
    let after = g.store.cursor(super::waits::FEED_READER).expect("still a place");
    assert!(after.through >= cursor.through, "the reader is where it was, or after");
    let report = tick(&mut g, 3);
    quiet(&report);
}

/// A try of this machine claimed with a short lease, through Run's own moves; started when asked.
fn claimed_try(g: &mut Gate, name: &str, lease: u64, started: bool) -> core_run::TryId {
    let here = super::due::run_here(g, Moment(1));
    let holder = core_run::Holder::worker(MachineId(g.machine), id("worker"), g.boot);
    let new = core_run::NewWork {
        work: core_run::WorkId(id(name)),
        kind: core_run::WorkKind::new(Name::new("gate.trial_work")),
        place: place(),
        paid: false,
        named: BTreeSet::from([MachineId(g.machine)]),
        root: None,
        started_under: core_run::StartedUnder { act: id(name), grant: None },
        parent: None,
    };
    let (try_id, batch) = core_run::enqueue(&g.store.snapshot(), &here, new, lease).expect("enqueued");
    write(g, batch, 1);
    let batch = core_run::claim_under_grant(&g.store.snapshot(), &here, try_id, holder, lease, true, None).expect("claimed");
    write(g, batch, 1);
    if started {
        let fence = core_run::read_try(&g.store.snapshot(), try_id).expect("the try").fence();
        let at = TryRef { try_id, fence };
        let core_run::Started::Running(batch) = core_run::start(&g.store.snapshot(), &here, at, &holder, true, None).expect("started")
        else {
            panic!("the Grant is live")
        };
        write(g, batch, 1);
    }
    try_id
}

#[test]
fn rn_4_a_lapsed_claim_closes_and_an_unconfirmed_try_is_never_started_again_by_itself() {
    let mut g = gate();
    // Both of a kind that may not be taken again; one never started, one started.
    let never = claimed_try(&mut g, "never started", 50, false);
    let began = claimed_try(&mut g, "started", 50, true);
    let report = tick(&mut g, 30);
    quiet(&report);
    let state = |g: &Gate, t| core_run::read_try(&g.store.snapshot(), t).expect("the try").state();
    assert_eq!(state(&g, never), TryState::Claimed, "the lease has not run out");
    let report = tick(&mut g, 100);
    quiet(&report);
    assert_eq!(state(&g, never), TryState::Closed, "run-2: a claim with no started entry lapses");
    assert_eq!(state(&g, began), TryState::Unconfirmed, "RN-4: it may have had an effect");
    let seq = g.seq();
    let report = tick(&mut g, 200);
    quiet(&report);
    assert_eq!(state(&g, began), TryState::Unconfirmed, "never started again by itself");
    assert!(g.seq() <= seq + 1, "and nothing more is written for it (at most the feed's acknowledgement)");
}

// ---------------------------------------------------------------------------------------------
// The budget
// ---------------------------------------------------------------------------------------------

/// Old-fix property GA18, the halves "neither denies nor charges work held only for pacing" and
/// "drains eligible work fairly when due": work the budget leaves is not refused, it stays owed,
/// the report says more, and the next ticks drain it. The tick charges nothing: money is held by
/// a paid act's own hold at the call.
#[test]
fn the_budget_stops_the_tick_and_says_more() {
    let mut g = gate();
    for row in ["a", "b", "c"] {
        index_marker(&mut g, row, 1);
    }
    let copy = own(&g);
    arm_trial(&mut g, 0, None, copy);
    let report = tick_with(&mut g, times(10), TickBudget { max_steps: 1 }, TRIAL_JOBS);
    quiet(&report);
    assert_eq!(report.drained, 1, "one piece of work");
    assert!(report.more);
    assert_eq!(report.next_wake, Some(Moment(10)), "now, when the budget ran out");
    assert_eq!(g.store.markers(&WORK_INDEX_OWED).len(), 2);
    assert!(firings(&g).is_empty(), "the due job waits for the next tick");
    let report = tick(&mut g, 11);
    quiet(&report);
    assert!(!report.more);
    assert!(g.store.markers(&WORK_INDEX_OWED).is_empty());
    assert_eq!(firings(&g), vec![(0, 1)]);
}

// ---------------------------------------------------------------------------------------------
// The markers whose carrier is outside the Store (`tick::owed`)
// ---------------------------------------------------------------------------------------------

#[test]
fn a_stop_asked_of_a_try_this_process_holds_is_confirmed_and_its_marker_cleared() {
    let mut g = gate();
    let try_id = claimed_try(&mut g, "to cancel", 1_000_000, true);
    let work = core_run::read_try(&g.store.snapshot(), try_id).expect("the try").work();
    // Run's cancel of a running try: it is stopping, and the stop is asked of its holder.
    let here = super::due::run_here(&g, Moment(2));
    let batch = core_run::cancel(&g.store.snapshot(), &here, work).expect("cancelled");
    write(&mut g, batch, 2);
    assert_eq!(g.store.markers(&core_run::WORK_ASK_STOP).len(), 1);
    assert_eq!(core_run::read_try(&g.store.snapshot(), try_id).expect("the try").state(), TryState::Stopping);
    let report = tick(&mut g, 3);
    quiet(&report);
    let tr = core_run::read_try(&g.store.snapshot(), try_id).expect("the try");
    assert_eq!((tr.state(), tr.closed_as()), (TryState::Closed, Some(&core_run::ClosedAs::Cancelled)), "stop_confirmed by the holder this tick stands for");
    assert!(g.store.markers(&core_run::WORK_ASK_STOP).is_empty());
    assert_eq!(report.drained, 1);
}

#[test]
fn a_refused_firings_notice_is_one_line_of_the_report_and_its_marker_goes() {
    let mut g = gate();
    let copy = own(&g);
    arm_trial(&mut g, 0, None, copy);
    let key = DueKey::new(TRIAL_JOB, None);
    // As Schedule's `refuse` owes it once (SC-7, C35).
    write(&mut g, Batch::new().owe(core_schedule::WORK_NOTICE_FIRING_REFUSED, key.bytes()), 1);
    let report = tick(&mut g, 2);
    let lines: Vec<&Refusal> = report.refused.iter().filter(|r| r.word == words::FIRING_REFUSED).collect();
    assert_eq!(lines.len(), 1, "{:?}", report.refused);
    assert!(lines[0].why.contains(TRIAL_JOB.as_str()), "it names the job: {}", lines[0].why);
    assert!(g.store.markers(&core_schedule::WORK_NOTICE_FIRING_REFUSED).is_empty());
}

#[test]
fn a_lends_clean_up_marker_goes_when_nothing_is_owed_and_stays_while_a_clean_up_is_owed() {
    use core_secret::custody::{EndReason, KIND_LEND, LendBasis, LendTarget, TABLE_LEND, WORK_LEND_CLEANUP};
    use core_secret::{LendId, LendRecord, LendState, SecretId};
    let mut g = gate();
    let ended = LendRecord {
        id: LendId(id("ended lend")),
        secret: SecretId(id("a kept value")),
        state: LendState::Ended,
        version: 1,
        holder: id("a sandbox's holder"),
        target: LendTarget::Sandbox(id("a sandbox")),
        until: Moment(10),
        basis: LendBasis::OwnerYes(id("the yes")),
        hold: None,
        renewals: 0,
        ended: Some(EndReason::Cutoff),
        cleaned_up: false,
    };
    let seen = LendRecord { id: LendId(id("seen lend")), cleaned_up: true, ..ended.clone() };
    let mut batch = Batch::new();
    for lend in [&ended, &seen] {
        batch = batch
            .put(Draft::of(RowKey::by_id(TABLE_LEND, lend.id.0), KIND_LEND, place(), lend))
            .owe(WORK_LEND_CLEANUP, lend.id.0.to_stored().to_vec());
    }
    // And a marker whose lend is not on this machine.
    batch = batch.owe(WORK_LEND_CLEANUP, id("no such lend").to_stored().to_vec());
    write(&mut g, batch, 1);
    let report = tick(&mut g, 2);
    quiet(&report);
    let left: Vec<Vec<u8>> = g.store.markers(&WORK_LEND_CLEANUP).into_iter().map(|m| m.key).collect();
    assert_eq!(left, vec![ended.id.0.to_stored().to_vec()], "only the clean-up owed stays: no port can see it done");
    assert_eq!(report.drained, 2);
}

#[test]
fn the_purposes_the_tick_makes_ids_under_are_in_the_cores_declaration() {
    let declared = crate::tables::core_purposes();
    for p in super::purposes() {
        assert!(declared.iter().any(|(_, q)| *q == p), "{p:?} is declared");
    }
}
