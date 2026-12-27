//! Tests of the tick's steps one by one. The vault is made with `Gate::open` (start C, in memory);
//! after the first tick has drained what the first commit owes, the test's own kinds and jobs are
//! laid beside the core's (the core's own declaration with a test job, which no pack could
//! declare under the `gate.` prefix). The rows a step needs are written through
//! `commit::commit_at` with the lower crates' own moves. The joined tests, with acts called
//! through `Gate::call`, are in `joined.rs`.

use super::due::{CoreMove, jobs_here};
use super::markers::{index_one, vector_one};
use super::*;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::{CallId, Ports};
use core_base::fingerprint::Purpose;
use core_checkin::{
    Act, AskId, AskRow, AskState, AskTo, Mode, ProofWanted, Reply, SettledBy, Settlement, Silence,
    Undo,
};
use core_decls::grant::HolderKind;
use core_decls::schedule::{JobDecl, When};
use core_grant::Reach;
use core_machine::MachineId;
use core_memory::index::{Embedder, WORK_INDEX_OWED, WORK_VECTOR, encode_row_key, vector_key};
use core_people::{PersonId, PersonKind};
use core_rows::store::{Draft, Indexed, KindDecl, RowKey, Shape, View};
use core_run::{TryRef, TryState};
use core_schedule::{ArmedBy, Arming, DueItem, DueKey, DueRow, InForce, Trigger};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const P: Purpose = Purpose::new("test.g7_tick");

const TRIAL_JOB: Name = Name::new("gate.trial_tick_job");
/// A job a person arms under a power no holder here holds.
const TRIAL_PERSON_JOB: Name = Name::new("gate.trial_person_job");
const TRIAL_ARM_POWER: Name = Name::new("gate.trial_arm");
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
    Holder {
        kind: HolderKind::Person,
        id: id("ada"),
    }
}

fn times(at: u64) -> Times {
    Times {
        recording: Moment(at),
        authority: Moment(at),
    }
}

/// The core's own declaration as `open` takes it, with the test's jobs and kinds.
fn test_tables() -> core_pack::Tables {
    test_tables_with(&[])
}

fn test_tables_with(more: &[KindDecl]) -> core_pack::Tables {
    let mut d = crate::tables::core_decl().expect("the core's own declaration");
    d.kinds.extend(more.iter().cloned());
    d.jobs
        .push(JobDecl::new(TRIAL_JOB, When::Every { period_ms: 100 }));
    d.jobs
        .push(JobDecl::new(TRIAL_RETRIED, When::Every { period_ms: 10_000 }).may_be_taken_again());
    d.jobs.push(
        JobDecl::new(TRIAL_PERSON_JOB, When::PerArming)
            .armed_under(TRIAL_ARM_POWER.clone())
            .under_power(TRIAL_ARM_POWER.clone()),
    );
    d.kinds
        .push(KindDecl::new(KIND_RAN, KIND_RAN, Shape::Table));
    d.kinds
        .push(KindDecl::new(KIND_NOTE, KIND_NOTE, Shape::Table));
    let mut memo = KindDecl::new(KIND_MEMO, core_rows::memory::TABLE_RECORD, Shape::Record);
    memo.indexed = Indexed {
        words: true,
        vector: true,
        graph: false,
    };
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
    quiet(&tick_with(
        &mut g,
        times(0),
        TickBudget::default(),
        TRIAL_JOBS,
    ));
    let tables = test_tables();
    commit::set_kinds(&mut g, &tables.kinds).expect("the test's kinds are handed to the Store");
    g.tables = Arc::new(tables);
    let resync = tick_with(&mut g, times(0), TickBudget::default(), TRIAL_JOBS);
    assert!(
        resync
            .refused
            .iter()
            .all(|r| r.word == core_rows::store::words::FEED_GAP),
        "{:?}",
        resync.refused
    );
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
    let n = g
        .store
        .snapshot()
        .get(&key)
        .and_then(|r| r.read::<u32>())
        .unwrap_or(0);
    Ok(CoreMove::batch(Batch::new().put(Draft::of(
        key,
        KIND_RAN,
        item.place,
        &(n + 1),
    ))))
}

fn trial_fails(_g: &mut Gate, _item: &DueItem, _times: Times) -> Result<CoreMove, Refusal> {
    Err(Refusal::new(TRIAL_FAILS, "the test's job fails every time"))
}

const TRIAL_JOBS: &[CoreJob] = &[
    CoreJob {
        job: TRIAL_JOB,
        what: "the test's job: one row per firing, keyed by the occurrence",
        declare: None,
        taken_again: false,
        run: trial_move,
    },
    CoreJob {
        job: TRIAL_RETRIED,
        what: "the test's job that may be taken again: it fails",
        declare: None,
        taken_again: false,
        run: trial_fails,
    },
    CoreJob {
        job: TRIAL_PERSON_JOB,
        what: "the test's person-armed job: one row per firing, keyed by the occurrence",
        declare: None,
        taken_again: false,
        run: trial_move,
    },
];

fn tick(g: &mut Gate, at: u64) -> TickReport {
    tick_with(g, times(at), TickBudget::default(), TRIAL_JOBS)
}

fn quiet(report: &TickReport) {
    assert!(
        report.refused.is_empty(),
        "the tick refused: {:?}",
        report.refused
    );
}

/// The test's job armed by the core, about `subject`, on the copy `armed_on`.
fn arm_trial(g: &mut Gate, at: u64, subject: Option<Id>, armed_on: Id) {
    arm_job(g, TRIAL_JOB, at, subject, armed_on);
}

fn arm_job(g: &mut Gate, job: Name, at: u64, subject: Option<Id>, armed_on: Id) {
    let job = g
        .tables
        .jobs
        .get(&job)
        .expect("the test's job is declared")
        .clone();
    let arming = Arming {
        now: Moment(at),
        place: place(),
        this_copy: armed_on,
        armed_by: None,
    };
    let batch = core_schedule::arm(
        &g.store.snapshot(),
        &job,
        subject,
        None,
        &InForce::new(),
        &arming,
    )
    .expect("armed");
    write(g, batch, at);
}

fn arm_under_missing_grant(g: &mut Gate, copy: Id) {
    let job = g
        .tables
        .jobs
        .get(&TRIAL_JOB)
        .expect("the test's job is declared")
        .clone();
    let arming = Arming {
        now: Moment(0),
        place: place(),
        this_copy: copy,
        armed_by: Some(ArmedBy {
            who: ada().id,
            grant: Some(id("a grant that does not stand")),
            by_arming_power: false,
        }),
    };
    let batch = core_schedule::arm(
        &g.store.snapshot(),
        &job,
        None,
        None,
        &InForce::new(),
        &arming,
    )
    .expect("armed");
    write(g, batch, 0);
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
        .map(|(k, r)| {
            (
                u64::from_be_bytes(k[..8].try_into().expect("8 bytes")),
                r.read::<u32>().expect("a count"),
            )
        })
        .collect()
}

fn index_marker(g: &mut Gate, row: &str, at: u64) {
    let key = RowKey::new(KIND_NOTE, row.as_bytes().to_vec());
    write(
        g,
        Batch::new().owe(WORK_INDEX_OWED, encode_row_key(&key)),
        at,
    );
}

// ---------------------------------------------------------------------------------------------
// The order and the tables
// ---------------------------------------------------------------------------------------------

#[test]
fn every_job_the_core_declares_has_a_move_and_every_move_a_declaration() {
    let core = crate::tables::core_declaration(&core_pack::declaration_part().verbs);
    for job in &core.jobs {
        assert!(
            CORE_JOBS.iter().any(|c| c.job == job.name),
            "the core job {} has a move",
            job.name
        );
    }
    for c in CORE_JOBS {
        let declared = core.jobs.iter().any(|j| j.name == c.job);
        assert!(
            declared != c.declare.is_some(),
            "{} is declared once: by the core or by the tick's table",
            c.job
        );
        assert!(
            c.taken_again,
            "{}: every core job may be taken again (C12, step 3 1.14)",
            c.job
        );
    }
    // Laid over the tables, every core job is "may be taken again" for the tick.
    let g = gate();
    let jobs = jobs_here(&g, CORE_JOBS);
    for c in CORE_JOBS {
        assert!(
            jobs.get(&c.job)
                .expect("the job may run here")
                .may_be_taken_again,
            "{}",
            c.job
        );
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
        g.root(Start::OwnersKey, times(at))
            .expect("root test vault");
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
    let body: Arc<dyn core_pack_api::CompiledBody + Send + Sync> = Arc::new(FixedBody(pin.clone()));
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
        writer: core_rows::memory::Writer {
            id: ada().id,
            class: core_rows::memory::WriterClass::Human,
        },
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
        occurred: None,
    };
    let (rid, batch) =
        core_memory::put_record(&g.store.snapshot(), &kind, &cx, new).expect("a record");
    write(g, batch, at);
    core_rows::memory::record_key(rid)
}

#[test]
fn a_vector_marker_with_an_embedder_is_filled_and_cleared_in_one_commit() {
    let mut g = gate();
    let row = memo(&mut g, 1);
    assert_eq!(
        g.store.markers(&WORK_VECTOR).len(),
        1,
        "the record's commit owes its vector"
    );
    let _embedder = bind_fixed_embedder(&mut g, 1);
    let report = tick(&mut g, 2);
    quiet(&report);
    assert!(
        g.store.markers(&WORK_VECTOR).is_empty(),
        "the marker was cleared"
    );
    let vector = g
        .store
        .snapshot()
        .get(&vector_key(&encode_row_key(&row)))
        .expect("the vector entry was written");
    let receipt = report
        .receipts
        .iter()
        .find(|r| r.verb == WORK_VECTOR)
        .expect("the drain's receipt");
    assert_eq!(
        vector.stamp.basis, receipt.id.0,
        "the vector and the clear are one commit"
    );
    assert!(report.drained >= 1);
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
    assert_eq!(
        g.store.markers(&WORK_INDEX_OWED),
        now,
        "the new marker is left for the next tick"
    );
    // The next tick takes the new one.
    let report = tick(&mut g, 4);
    quiet(&report);
    assert!(g.store.markers(&WORK_INDEX_OWED).is_empty());
    // And a vector marker the same way.
    let embedder = bind_fixed_embedder(&mut g, 5);
    let row = memo(&mut g, 5);
    let taken = g.store.markers(&WORK_VECTOR).remove(0);
    write(
        &mut g,
        Batch::new().owe(WORK_VECTOR, encode_row_key(&row)),
        6,
    );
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
        proof: ProofWanted {
            answer: None,
            quorum: None,
            window_ms: None,
        },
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
        power_ask: None,
        unknown_send: None,
    }
}

fn settled(g: &mut Gate, ask: AskId, state: AskState, reply: Option<Reply>, at: u64) {
    let row = ask_row(ask, state, reply);
    let batch = Batch::new()
        .put(Draft::of(
            core_checkin::ask_key(ask),
            core_checkin::KIND_ASK,
            place(),
            &row,
        ))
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
    assert_eq!(
        g.store.markers(&core_checkin::WORK_SETTLED),
        before,
        "the same marker, the same token"
    );
    assert!(
        !report
            .receipts
            .iter()
            .any(|r| r.verb == core_checkin::WORK_SETTLED)
    );
    assert_eq!(report.drained, 0);
}

// Loss: a go read before the erase resumes a send made from the erased row, under the earlier approval.
#[test]
fn a_settled_erase_is_taken_on_before_another_settled_go() {
    let mut g = gate();
    let (one, two) = (id("settled one"), id("settled two"));
    let (go, erase) = if one.to_stored() < two.to_stored() {
        (one, two)
    } else {
        (two, one)
    };
    let settle = |g: &mut Gate, ask: AskId, held: Id, class: Name, at: u64| {
        let mut row = ask_row(ask, AskState::Answered, Some(Reply::ApproveOnce));
        row.act.held_act = held;
        row.act.class = class;
        let batch = Batch::new()
            .put(Draft::of(
                core_checkin::ask_key(ask),
                core_checkin::KIND_ASK,
                place(),
                &row,
            ))
            .owe(core_checkin::WORK_SETTLED, ask.0.to_stored().to_vec());
        write(g, batch, at);
    };
    settle(
        &mut g,
        AskId(go),
        id("held go"),
        core_checkin::classes::REVERSIBLE_WORK,
        1,
    );
    settle(
        &mut g,
        AskId(erase),
        id("held erase"),
        core_checkin::classes::ERASE.clone(),
        2,
    );
    let report = tick(&mut g, 10);
    let settled: Vec<CallId> = report
        .receipts
        .iter()
        .filter(|r| r.verb == core_checkin::WORK_SETTLED)
        .map(|r| r.call)
        .collect();
    let call_of = |ask: Id| core_call(&core_checkin::WORK_SETTLED, &ask.to_stored(), Moment(10));
    assert_eq!(
        settled,
        vec![call_of(erase), call_of(go)],
        "the erase is taken on first, though its marker stands after the go's: {report:?}"
    );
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
    assert_eq!(
        firings(&g),
        vec![(0, 1)],
        "one firing, of the occurrence at 0"
    );
    let row = due_row(&g, None);
    assert_eq!(row.started_at(), None, "finished: the start marker is gone");
    assert_eq!(row.finished_at(), Some(Moment(10)));
    assert_eq!(
        row.next_due(),
        Moment(100),
        "SC-2: counts on along its grid"
    );
    assert!(
        core_schedule::index_faults(&g.store.snapshot()).is_empty(),
        "SC-1"
    );
    // SC-6: the firing was claimed as a Run, and its work ended done.
    let key = DueKey::new(TRIAL_JOB, None);
    let work = core_run::read_work(
        &g.store.snapshot(),
        core_run::work_of_occurrence(&key, Moment(0)),
    )
    .expect("the work of the occurrence at 0");
    assert_eq!(work.outcome(), Some(&core_run::WorkOutcome::Done));
    assert!(
        core_run::read_work(
            &g.store.snapshot(),
            core_run::work_of_occurrence(&key, Moment(100))
        )
        .is_none(),
        "the next occurrence is new work, not yet made"
    );
    // SC-8: not before its due time.
    let report = tick(&mut g, 50);
    quiet(&report);
    assert_eq!(firings(&g), vec![(0, 1)]);
    assert_eq!(
        report.next_wake,
        Some(Moment(100)),
        "the host may sleep until the next occurrence"
    );
    // The next occurrence, once.
    tick(&mut g, 100);
    assert_eq!(firings(&g), vec![(0, 1), (100, 1)]);
    assert_eq!(due_row(&g, None).next_due(), Moment(200));
}

/// Guards a firing running on a Grant that no longer stands behind its arming.
#[test]
fn sc_7_a_core_armed_firing_whose_armer_grant_no_longer_stands_runs_nothing() {
    let mut g = gate();
    let copy = own(&g);
    arm_under_missing_grant(&mut g, copy);
    tick(&mut g, 10);
    assert!(
        firings(&g).is_empty(),
        "the firing ran on a Grant that does not stand: {:?}",
        firings(&g)
    );
}

/// Guards a person-armed firing running after its armer lost the arming power.
#[test]
fn sc_7_a_person_armed_firing_whose_armer_holds_no_power_runs_nothing() {
    let mut g = gate();
    let copy = own(&g);
    let job = g
        .tables
        .jobs
        .get(&TRIAL_PERSON_JOB)
        .expect("the test's job is declared")
        .clone();
    let arming = Arming {
        now: Moment(0),
        place: place(),
        this_copy: copy,
        armed_by: Some(ArmedBy {
            who: ada().id,
            grant: None,
            by_arming_power: true,
        }),
    };
    let batch = core_schedule::arm(
        &g.store.snapshot(),
        &job,
        None,
        Some(Trigger::At(Moment(0))),
        &InForce::new(),
        &arming,
    )
    .expect("armed");
    write(&mut g, batch, 0);
    tick(&mut g, 10);
    assert!(
        firings(&g).is_empty(),
        "the firing ran on an arming whose power its armer does not hold: {:?}",
        firings(&g)
    );
}

/// Guards the same money being freed twice when a possibly paid read's hold is given back on grant loss.
#[test]
fn a_hold_whose_paid_read_may_have_been_paid_is_not_given_back_on_grant_loss() {
    use core_line::{
        Cap, HeldFor, HoldAnswer, HoldRequest, HoldState, LineSpec, ThisMachine, Unit, UnitClass,
    };
    let mut g = gate();
    let copy = own(&g);
    arm_under_missing_grant(&mut g, copy);
    let items = core_schedule::due(&g.store.snapshot(), Moment(10), &super::due::this_copy(&g));
    let item = items
        .into_iter()
        .find(|item| item.key.job == TRIAL_JOB)
        .expect("the firing is due");
    let work = core_run::work_of_due(&item);
    let act = Id::of(PURPOSE_TICK, &[b"firing", &work.0.to_stored()]);
    // A hold left held for the firing's act, as an earlier tick left it.
    let unit = Unit::new(UnitClass::Cash, Name::new("usd"));
    let spec = LineSpec {
        payer: id("payer"),
        unit: unit.clone(),
        place: place(),
        issuer: None,
    };
    let here = ThisMachine {
        machine: MachineId(g.machine),
        machines: &g.folded.machine,
    };
    let (line, batch) =
        core_line::open_line(&g.store.snapshot(), &here, &spec, id("the firing's line"))
            .expect("a line opens");
    write(&mut g, batch, 1);
    let here = ThisMachine {
        machine: MachineId(g.machine),
        machines: &g.folded.machine,
    };
    let ask = HoldRequest {
        line,
        amount: 50,
        unit,
        held_for: HeldFor::Act(act),
    };
    let HoldAnswer::Held { batch, hold } =
        core_line::hold(&g.store.snapshot(), &here, &ask, Cap::AtMost(10_000), None)
            .expect("a hold")
    else {
        panic!("this machine is the issuer, so the hold is written here")
    };
    write(&mut g, batch, 2);
    let hold = hold.hold;
    // The act's paid read left and no answer is at hand: it may have been paid for.
    let paid = crate::effect::PaidRead {
        call: CallId(act),
        verb: TRIAL_JOB,
        actor: ada(),
        for_whom: ada(),
        place: place(),
        port: Name::new("gate.trial_port"),
        operation: Name::new("gate.trial_port.read"),
        request: id("the paid read"),
        hold: Some(hold),
        written: Moment(3),
        read: Vec::new(),
        answer: None,
        used: None,
        act_request: None,
        pricing: None,
    };
    let paid_key = RowKey::by_id(crate::kinds::TABLE_PAID_READ, act);
    let paid_draft = Draft::in_form(paid_key, crate::kinds::KIND_PAID_READ, place(), &paid)
        .expect("a paid read has a stored form");
    write(&mut g, Batch::new().put(paid_draft), 3);
    tick(&mut g, 10);
    assert_eq!(
        due_row(&g, None).failures(),
        1,
        "the row was refused as the Grant's loss"
    );
    assert!(
        firings(&g).is_empty(),
        "the firing ran nothing: {:?}",
        firings(&g)
    );
    assert_eq!(
        core_line::read_hold(&g.store.snapshot(), &hold)
            .expect("the hold is stored")
            .state,
        HoldState::Held,
        "the hold stays held: the paid read may have been paid"
    );
}

/// Guards an owed purge being lost when only its marker is cleared at tick.
#[test]
fn an_owed_purge_lands_at_tick_and_is_not_only_cleared() {
    let mut g = gate();
    let row = memo(&mut g, 1);
    let cx = core_rows::memory::WriteContext {
        writer: core_rows::memory::Writer {
            id: ada().id,
            class: core_rows::memory::WriterClass::Human,
        },
        at: Moment(2),
    };
    let (_, batch) =
        core_memory::erase_begin(&g.store.snapshot(), &cx, &row).expect("the erase begins");
    write(&mut g, batch, 2);
    assert_eq!(
        g.store.markers(&core_memory::words::WORK_ERASE_PURGE).len(),
        1,
        "the purge is owed on disk"
    );
    tick(&mut g, 3);
    assert!(
        g.store.snapshot().get(&row).is_none(),
        "the purge landed: the erased row is gone"
    );
    assert!(
        g.store
            .markers(&core_memory::words::WORK_ERASE_PURGE)
            .is_empty(),
        "the marker went with the purge"
    );
}

#[test]
fn ga_10_on_a_copy_that_has_not_joined_a_due_row_of_the_image_is_not_claimed_and_index_work_drains()
{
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
    assert_eq!(
        image_row.started_at(),
        None,
        "no start marker on the image's row"
    );
    assert_eq!(image_row.finished_at(), None, "and it did not run");
    assert_eq!(
        image_row.next_due(),
        Moment(0),
        "it waits, still due, until the copy joins"
    );
    assert_eq!(
        due_row(&g, own_row).finished_at(),
        Some(Moment(10)),
        "the copy's own row ran (schedule-3)"
    );
    assert_eq!(firings(&g), vec![(0, 1)], "one firing: the copy's own");
    let key = DueKey::new(TRIAL_JOB, None);
    assert!(
        core_run::read_work(
            &g.store.snapshot(),
            core_run::work_of_occurrence(&key, Moment(0))
        )
        .is_none(),
        "no work claimed"
    );
    assert!(
        g.store.markers(&WORK_INDEX_OWED).is_empty(),
        "the copy's own index work drained"
    );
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
    assert!(
        report.refused.iter().any(|r| r.word == words::NO_CORE_MOVE),
        "{:?}",
        report.refused
    );
    let row = due_row(&g, None);
    assert_eq!(row.started_at(), None, "the start marker was answered");
    // A job not taken again: Run's rule ends the occurrence (schedule-10), and the job counts on.
    assert_eq!(row.next_due(), Moment(100));
    let report = tick_with(&mut g, times(20), TickBudget::default(), CORE_JOBS);
    assert!(
        report.refused.is_empty(),
        "nothing fires again before its next occurrence: {:?}",
        report.refused
    );
}

#[test]
fn sc_9_a_job_taken_again_backs_off_and_its_next_firing_is_the_same_works_next_try() {
    let mut g = gate();
    let copy = own(&g);
    arm_job(&mut g, TRIAL_RETRIED, 0, None, copy);
    let key = DueKey::new(TRIAL_RETRIED, None);
    let report = tick(&mut g, 10);
    assert_eq!(
        report
            .refused
            .iter()
            .map(|r| r.word.clone())
            .collect::<Vec<_>>(),
        vec![TRIAL_FAILS]
    );
    let row = g
        .store
        .snapshot()
        .get(&key.row_key())
        .and_then(|r| DueRow::from_row(&r))
        .expect("the row stays");
    assert_eq!(row.failures(), 1, "one failure");
    assert_eq!(
        row.next_due(),
        Moment(0),
        "the occurrence is kept: the grid never moves"
    );
    let again = row.due_at();
    assert!(
        again > Moment(10),
        "SC-9: due later by the back-off, never at once"
    );
    // Before the back-off ends, nothing fires: no loop.
    let report = tick(&mut g, again.0 - 1);
    quiet(&report);
    // At its end the Schedule fires the same occurrence; Run makes it the next try of the same work.
    let report = tick(&mut g, again.0);
    assert_eq!(report.refused.len(), 1, "{:?}", report.refused);
    let work = core_run::read_work(
        &g.store.snapshot(),
        core_run::work_of_occurrence(&key, Moment(0)),
    )
    .expect("one work");
    assert_eq!(
        work.tries(),
        2,
        "schedule-10 by Run's rule: the Schedule says when, the Run says whether"
    );
    assert_eq!(work.outcome(), None, "still open: the core may try again");
    let row = g
        .store
        .snapshot()
        .get(&key.row_key())
        .and_then(|r| DueRow::from_row(&r))
        .expect("the row stays");
    assert_eq!(row.failures(), 2);
    assert!(row.due_at() > again, "and backs off again");
}

// ---------------------------------------------------------------------------------------------
// Step 4: waits that wake
// ---------------------------------------------------------------------------------------------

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
        started_under: core_run::StartedUnder {
            act: id(name),
            grant: None,
        },
        parent: None,
    };
    let (try_id, batch) =
        core_run::enqueue(&g.store.snapshot(), &here, new, lease).expect("enqueued");
    write(g, batch, 1);
    let batch = core_run::claim_under_grant(
        &g.store.snapshot(),
        &here,
        try_id,
        holder,
        lease,
        true,
        None,
    )
    .expect("claimed");
    write(g, batch, 1);
    if started {
        let fence = core_run::read_try(&g.store.snapshot(), try_id)
            .expect("the try")
            .fence();
        let at = TryRef { try_id, fence };
        let core_run::Started::Running(batch) =
            core_run::start(&g.store.snapshot(), &here, at, &holder, true, None).expect("started")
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
    let state = |g: &Gate, t| {
        core_run::read_try(&g.store.snapshot(), t)
            .expect("the try")
            .state()
    };
    assert_eq!(
        state(&g, never),
        TryState::Claimed,
        "the lease has not run out"
    );
    let report = tick(&mut g, 100);
    quiet(&report);
    assert_eq!(
        state(&g, never),
        TryState::Closed,
        "run-2: a claim with no started entry lapses"
    );
    assert_eq!(
        state(&g, began),
        TryState::Unconfirmed,
        "RN-4: it may have had an effect"
    );
    let seq = g.seq();
    let report = tick(&mut g, 200);
    quiet(&report);
    assert_eq!(
        state(&g, began),
        TryState::Unconfirmed,
        "never started again by itself"
    );
    assert!(
        g.seq() <= seq + 1,
        "and nothing more is written for it (at most the feed's acknowledgement)"
    );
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
    assert_eq!(
        report.next_wake,
        Some(Moment(10)),
        "now, when the budget ran out"
    );
    assert_eq!(g.store.markers(&WORK_INDEX_OWED).len(), 2);
    assert!(
        firings(&g).is_empty(),
        "the due job waits for the next tick"
    );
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
    let work = core_run::read_try(&g.store.snapshot(), try_id)
        .expect("the try")
        .work();
    // Run's cancel of a running try: it is stopping, and the stop is asked of its holder.
    let here = super::due::run_here(&g, Moment(2));
    let batch = core_run::cancel(&g.store.snapshot(), &here, work).expect("cancelled");
    write(&mut g, batch, 2);
    assert_eq!(g.store.markers(&core_run::WORK_ASK_STOP).len(), 1);
    assert_eq!(
        core_run::read_try(&g.store.snapshot(), try_id)
            .expect("the try")
            .state(),
        TryState::Stopping
    );
    let report = tick(&mut g, 3);
    quiet(&report);
    let tr = core_run::read_try(&g.store.snapshot(), try_id).expect("the try");
    assert_eq!(
        (tr.state(), tr.closed_as()),
        (TryState::Closed, Some(&core_run::ClosedAs::Cancelled)),
        "stop_confirmed by the holder this tick stands for"
    );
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
    write(
        &mut g,
        Batch::new().owe(core_schedule::WORK_NOTICE_FIRING_REFUSED, key.bytes()),
        1,
    );
    let report = tick(&mut g, 2);
    let lines: Vec<&Refusal> = report
        .refused
        .iter()
        .filter(|r| r.word == words::FIRING_REFUSED)
        .collect();
    assert_eq!(lines.len(), 1, "{:?}", report.refused);
    assert!(
        lines[0].why.contains(TRIAL_JOB.as_str()),
        "it names the job: {}",
        lines[0].why
    );
    assert!(
        g.store
            .markers(&core_schedule::WORK_NOTICE_FIRING_REFUSED)
            .is_empty()
    );
}

#[test]
fn a_lends_clean_up_marker_goes_when_nothing_is_owed_and_stays_while_a_clean_up_is_owed() {
    use core_secret::custody::{
        EndReason, KIND_LEND, LendBasis, LendTarget, TABLE_LEND, WORK_LEND_CLEANUP,
    };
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
    let seen = LendRecord {
        id: LendId(id("seen lend")),
        cleaned_up: true,
        ..ended.clone()
    };
    let mut batch = Batch::new();
    for lend in [&ended, &seen] {
        batch = batch
            .put(Draft::of(
                RowKey::by_id(TABLE_LEND, lend.id.0),
                KIND_LEND,
                place(),
                lend,
            ))
            .owe(WORK_LEND_CLEANUP, lend.id.0.to_stored().to_vec());
    }
    // And a marker whose lend is not on this machine.
    batch = batch.owe(WORK_LEND_CLEANUP, id("no such lend").to_stored().to_vec());
    write(&mut g, batch, 1);
    let report = tick(&mut g, 2);
    quiet(&report);
    let left: Vec<Vec<u8>> = g
        .store
        .markers(&WORK_LEND_CLEANUP)
        .into_iter()
        .map(|m| m.key)
        .collect();
    assert_eq!(
        left,
        vec![ended.id.0.to_stored().to_vec()],
        "only the clean-up owed stays: no port can see it done"
    );
    assert_eq!(report.drained, 2);
}

#[test]
fn the_purposes_the_tick_makes_ids_under_are_in_the_cores_declaration() {
    let declared = crate::tables::core_purposes();
    for p in super::purposes() {
        assert!(declared.iter().any(|(_, q)| *q == p), "{p:?} is declared");
    }
}

#[test]
fn stood_down_open_try_closes_cleanly_before_earlier_boot_and_lapsed_recovery() {
    let mut g = gate();
    let peer = MachineId(id("home peer"));
    let work = core_run::WorkId(id("stood down work"));
    let here = super::due::run_here(&g, Moment(1));
    let old_boot = id("earlier boot");
    let holder = core_run::Holder::worker(MachineId(g.machine), id("worker"), old_boot);
    let new = core_run::NewWork {
        work,
        kind: core_run::WorkKind::new(Name::new("gate.trial_work")).may_be_taken_again(),
        place: place(),
        paid: false,
        named: BTreeSet::from([MachineId(g.machine), peer]),
        root: None,
        started_under: core_run::StartedUnder {
            act: id("stood down act"),
            grant: None,
        },
        parent: None,
    };
    let (try_id, batch) = core_run::enqueue(&g.store.snapshot(), &here, new, 50).expect("enqueued");
    write(&mut g, batch, 1);
    let batch =
        core_run::claim_under_grant(&g.store.snapshot(), &here, try_id, holder, 50, true, None)
            .expect("claimed");
    write(&mut g, batch, 1);
    let fence = core_run::read_try(&g.store.snapshot(), try_id)
        .expect("the try")
        .fence();
    let at = TryRef { try_id, fence };
    let core_run::Started::Running(batch) =
        core_run::start(&g.store.snapshot(), &here, at, &holder, true, None).expect("started")
    else {
        panic!("expected running");
    };
    write(&mut g, batch, 1);

    // Peer takes over at fence 2 after lease expiry; its WorkRow arrives here.
    let peer_here = core_run::Here {
        machine: peer,
        copy: g.copy,
        now: Moment(100),
    };
    let (_, taken) = core_run::take_over(
        &g.store.snapshot(),
        &peer_here,
        work,
        &core_machine::MachinePart::default(),
        0,
        50,
    )
    .expect("peer takes over");
    let work_key = core_run::work_key(work);
    let work_put = taken
        .wants
        .into_iter()
        .find(|w| matches!(w, core_rows::store::Want::Put(d) if d.key == work_key))
        .expect("take_over writes WorkRow");
    let core_rows::store::Want::Put(work_draft) = work_put else {
        unreachable!()
    };
    write(&mut g, Batch::new().put(work_draft), 100);

    let report = tick(&mut g, 100);
    quiet(&report);
    let tr = core_run::read_try(&g.store.snapshot(), try_id).expect("the try");
    assert_eq!(tr.state(), TryState::Closed);
    assert_eq!(tr.closed_as(), Some(&core_run::ClosedAs::StoodDown));
}

// The tick laboratory's two-machine case: the same pack on Home and a paired copy
// whose store can be reopened between the start and the end of a try.
const TICK_PACK: Name = Name::new("ticktrial");
const LOCAL_JOB: Name = Name::new("ticktrial.local");
const HOME_JOB: Name = Name::new("ticktrial.home");
const STEP: Name = Name::new("ticktrial.step");
const ONCE: Name = Name::new("ticktrial.once");

fn tick_pack() -> core_pack_api::Declaration {
    use core_decls::schedule::LapseAfter;
    use core_pack_api::{
        BodyForm, Callers, Declaration, EffectDecl, Undo, VerbDecl, Version, WorkDecl,
    };

    let mut d = Declaration::new(TICK_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let form = Name::new("ticktrial.bytes");
    let keep = Name::new("ticktrial.keep");
    d.effects.push(EffectDecl {
        name: keep.clone(),
        guarded: false,
    });
    d.verbs = vec![
        VerbDecl::read(LOCAL_JOB, form.clone(), form.clone()),
        VerbDecl::read(HOME_JOB, form.clone(), form.clone()),
    ];
    for kind in [STEP, ONCE] {
        d.verbs.push(VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                kind,
                form.clone(),
                form.clone(),
                core_checkin::classes::STANDING_GRANT_WORK,
                Undo::Unstated,
                std::slice::from_ref(&keep),
            )
        });
    }
    d.grant_asked
        .powers
        .extend([LOCAL_JOB, HOME_JOB, STEP, ONCE]);
    d.jobs = vec![
        JobDecl::new(LOCAL_JOB, When::Deadline),
        JobDecl::new(HOME_JOB, When::Deadline)
            .on_the_home_machine()
            .may_be_taken_again()
            .lapse_after(LapseAfter::Fixed { ms: 5 }),
    ];
    d.work.push(WorkDecl::new(STEP).may_be_taken_again(&[]));
    d.work.push(WorkDecl::new(ONCE));
    d
}

struct TickBody;

impl core_pack_api::CompiledBody for TickBody {
    fn pin(&self) -> core_pack_api::Pin {
        tick_pack().pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &core_pack_api::ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn core_pack_api::CoreCalls,
    ) -> Result<core_pack_api::Answer, Refusal> {
        if *name == STEP || *name == ONCE {
            core_pack_api::WorkTry::read(input)?;
        }
        Ok(core_pack_api::Answer::default())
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

fn open_tick_peer(dir: &tempfile::TempDir, at: u64) -> Gate {
    OpenArgs::new(
        StoreAt::Folder(dir.path().join("peer")),
        core_secret::Keystore::open(&dir.path().join("keys")).unwrap(),
        times(at),
    )
    .start(Start::Joining)
    .compiled(vec![tick_pack()])
    .bodies(vec![Arc::new(TickBody)])
    .open()
    .unwrap()
}

fn open_tick_home(dir: &tempfile::TempDir, at: u64, start: Start) -> Gate {
    OpenArgs::new(
        StoreAt::Folder(dir.path().join("home")),
        core_secret::Keystore::open(&dir.path().join("home-keys")).unwrap(),
        times(at),
    )
    .start(start)
    .first_person("Ada")
    .compiled(vec![tick_pack()])
    .bodies(vec![Arc::new(TickBody)])
    .open()
    .unwrap()
}

fn paired_tick_peer(dir: &tempfile::TempDir) -> Gate {
    paired_tick_machines(dir).1
}

fn paired_tick_machines(dir: &tempfile::TempDir) -> (Gate, Gate) {
    use crate::core_body::part_b::machine::{
        REDEEM, ResidenceArgs, SET_RESIDENCE, SHOW_LINK, ShowLinkArgs,
    };
    use crate::{CallAnswer, CallReq};

    let mut home = open_tick_home(dir, 1, Start::OwnersKey);
    let owner = |g: &mut Gate, verb: Name, args: Vec<u8>, at| {
        let call = CallId(id(verb.as_str()));
        let req = CallReq {
            call,
            verb,
            input: core_pack_api::ActInput {
                args,
                ..Default::default()
            }
            .encode(),
            presented: g.present_signing_key(call, times(at)).unwrap(),
            for_whom: None,
            place: core_vault::log::log_place(),
        };
        match g.call(req, times(at)) {
            CallAnswer::Done { output, .. } => output,
            answer => panic!("{answer:?}"),
        }
    };
    owner(
        &mut home,
        core_pack::verbs::INSTALL,
        tick_pack().encode(),
        2,
    );
    home.tick(times(3), TickBudget::default());
    let mut peer = open_tick_peer(dir, 4);
    let link = ShowLinkArgs {
        reach: Reach::Vault,
        answer: Some(core_machine::pairing::LinkAnswer {
            owner: home.first_person().unwrap(),
            class: core_machine::MachineClass::Yours,
        }),
        temporary: None,
    };
    let offer = owner(
        &mut home,
        SHOW_LINK,
        postcard::to_allocvec(&link).unwrap(),
        5,
    );
    let answer = peer
        .answer_pairing(&postcard::from_bytes(&offer).unwrap(), times(6))
        .unwrap();
    owner(
        &mut home,
        REDEEM,
        postcard::to_allocvec(&answer).unwrap(),
        7,
    );
    let copy = ResidenceArgs {
        machine: MachineId(peer.machine),
        level: core_machine::ResidenceLevel::FullCopy,
    };
    owner(
        &mut home,
        SET_RESIDENCE,
        postcard::to_allocvec(&copy).unwrap(),
        8,
    );
    crate::receive::exchange_until_quiet(&mut home, &mut peer, times(9), 10);
    peer.tick(times(10), TickBudget::default());
    assert!(peer.verbs.get(&STEP).is_some());
    assert!(peer.copy.joined);
    assert_eq!(
        peer.folded.machine.effective_home(),
        Some(MachineId(home.machine))
    );
    assert!(peer.may_act_now(times(10), None).is_err());
    (home, peer)
}

fn deadline(g: &mut Gate, job: Name, at: u64) -> DueKey {
    let key = DueKey::new(job, Some(id(&format!("deadline {at}"))));
    let arming = Arming {
        now: Moment(15),
        place: place(),
        this_copy: own(g),
        armed_by: None,
    };
    let batch = core_schedule::arm(
        &g.store.snapshot(),
        g.tables.jobs.get(&key.job).unwrap(),
        key.subject,
        Some(Trigger::At(Moment(at))),
        &InForce::new(),
        &arming,
    )
    .unwrap();
    write(g, batch, 15);
    key
}

#[test]
fn p02_tick_every_machine_job_and_lapse_run_on_paired_non_home_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut peer = paired_tick_peer(&dir);
    let expired = deadline(&mut peer, HOME_JOB, 20);
    let waiting = deadline(&mut peer, HOME_JOB, 29);
    let local = deadline(&mut peer, LOCAL_JOB, 30);
    let report = peer.tick(times(30), TickBudget::default());
    let view = peer.store.snapshot();
    let work = |key, at| core_run::read_work(&view, core_run::work_of_occurrence(key, Moment(at)));
    assert_eq!(
        work(&local, 30).unwrap().outcome(),
        Some(&core_run::WorkOutcome::Done),
        "{:?}",
        report.refused
    );
    assert_eq!(report.refused.len(), 1, "{:?}", report.refused);
    assert_eq!(
        report.refused[0].word,
        core_schedule::words::PAST_ITS_WINDOW
    );
    assert!(view.get(&expired.row_key()).is_none());
    assert!(work(&expired, 20).is_none());
    assert!(view.get(&waiting.row_key()).is_some());
    assert!(work(&waiting, 29).is_none());
}

fn queue_step(g: &mut Gate, key: &str, at: u64) -> core_run::WorkId {
    queue_tick_work(g, STEP, key, at)
}

fn queue_tick_work(g: &mut Gate, kind: Name, key: &str, at: u64) -> core_run::WorkId {
    let here = due::run_here(g, Moment(at));
    let (pack, decl) = &g.tables.work[&kind];
    let new = core_run::NewPackWork {
        pack,
        kind: &kind,
        may_be_taken_again: decl.may_be_taken_again,
        tried_again_on: &decl.tried_again_on,
        key: key.as_bytes(),
        bytes: &[],
        place: place(),
        started_under: core_run::StartedUnder {
            act: id(key),
            grant: None,
        },
        asker: None,
        started_by: None,
    };
    let work = core_run::pack_work_id(new.pack, new.kind, new.key);
    let batch = core_run::enqueue_pack_work(&g.store.snapshot(), &here, new, 60).unwrap();
    write(g, batch, at);
    work
}

#[test]
fn p02_tick_pack_work_left_behind_and_peer_owned_run_on_non_home_while_fenced_restart_stays_blocked()
 {
    let dir = tempfile::tempdir().unwrap();
    let mut peer = paired_tick_peer(&dir);
    let over = queue_step(&mut peer, "over", 20);
    let here = due::run_here(&peer, Moment(21));
    let batch = core_run::cancel(&peer.store.snapshot(), &here, over).unwrap();
    write(&mut peer, batch, 21);
    assert!(core_run::pack_work_left_behind(&peer.store.snapshot(), over).is_some());
    let local = queue_step(&mut peer, "local", 22);
    let report = peer.tick(times(23), TickBudget::default());
    quiet(&report);
    assert!(core_run::read_pack_work(&peer.store.snapshot(), over).is_none());
    let run = core_run::read_work(&peer.store.snapshot(), local).unwrap();
    assert_eq!(run.outcome(), Some(&core_run::WorkOutcome::Done));
    assert!(
        report
            .receipts
            .iter()
            .any(|r| r.verb == STEP && r.machine == peer.machine)
    );

    let interrupted = queue_step(&mut peer, "interrupted", 24);
    run_steps(
        &mut peer,
        times(25),
        TickBudget::default(),
        CORE_JOBS,
        Some(b"work started"),
    );
    let ready = queue_step(&mut peer, "not started", 26);
    let before = core_run::open_try_of(&peer.store.snapshot(), interrupted).unwrap();
    assert_eq!(before.state(), TryState::Running);
    drop(peer);
    let mut peer = open_tick_peer(&dir, 27);
    assert_eq!(peer.reconnect_state().phase, crate::ReconnectPhase::Fenced);
    assert_ne!(before.holder().unwrap().boot, peer.boot);
    for at in [28, 1_000_000] {
        let report = peer.tick(times(at), TickBudget::default());
        assert!(!report.receipts.iter().any(|r| r.verb == STEP));
        let view = peer.store.snapshot();
        assert_eq!(core_run::open_try_of(&view, interrupted).unwrap(), before);
        let pending = core_run::open_try_of(&view, ready).unwrap();
        assert_eq!(pending.state(), TryState::Ready);
        assert_eq!(pending.number(), 1);
    }
}

#[test]
fn p02_fenced_paired_home_does_not_claim_ready_non_repeatable_pack_work_before_ready() {
    use crate::{ReconnectBlockReason, ReconnectPhase};

    let dir = tempfile::tempdir().unwrap();
    let (mut home, peer) = paired_tick_machines(&dir);
    let work = queue_tick_work(&mut home, ONCE, "not started", 20);
    let ready = core_run::open_try_of(&home.store.snapshot(), work).unwrap();
    assert_eq!(ready.state(), TryState::Ready);
    assert!(ready.holder().is_none());
    assert!(!ready.started());
    assert_eq!(ready.number(), 1);
    home.rotate_reconnect_fence(ReconnectBlockReason::RestartFenced);
    drop(home);

    let mut home = open_tick_home(&dir, 21, Start::NoRootYet);
    assert!(home.copy.joined);
    assert!(home.folded.machine.is_in(&MachineId(peer.machine)));
    assert!(due::home_in_force(&home, &home.store.snapshot()));
    assert!(home.verbs.get(&ONCE).is_some());
    assert!(home.tables.work.contains_key(&ONCE));
    let run = core_run::read_work(&home.store.snapshot(), work).unwrap();
    assert!(!run.kind().may_be_taken_again);
    let executor = run.executor().unwrap();
    assert_eq!(executor.machine, MachineId(home.machine));

    let state = home.reconnect_state();
    assert_eq!(state.phase, ReconnectPhase::Fenced);
    assert_eq!(state.reason, Some(ReconnectBlockReason::RestartFenced));
    for at in [22, 40, 79] {
        assert!(home.may_act_now(times(at), None).is_err());
        assert!(executor.lease_live(Moment(at)));

        let report = home.tick(times(at), TickBudget::default());
        assert_eq!(home.reconnect_state().phase, ReconnectPhase::Fenced);
        assert!(!report.receipts.iter().any(|r| r.verb == ONCE));
        let view = home.store.snapshot();
        assert!(core_run::read_pack_work(&view, work).is_some());
        assert_eq!(core_run::open_try_of(&view, work).unwrap(), ready);
    }
}
