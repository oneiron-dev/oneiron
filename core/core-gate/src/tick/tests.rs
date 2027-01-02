//! The trial jobs use the core namespace, which a pack cannot declare.
//! All their firings advance through the real schedule and commit path.

use super::due::{CoreMove, jobs_here};
use super::markers::{index_one, vector_one};
use super::*;
use crate::host::model_channel::{ChannelKind, test_link};
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::CallId;
use crate::walk::{
    bench::{at as times, done, local_work, owner},
    paired::{disk, pair},
    verbs::verbs,
};
use core_base::fingerprint::Purpose;
use core_checkin::{
    Act, AskId, AskRow, AskState, AskTo, Mode, ProofWanted, Reply, SettledBy, Settlement, Silence,
    Undo,
};
use core_decls::schedule::{JobDecl, When};
use core_grant::Reach;
use core_machine::MachineId;
use core_memory::index::{Embedder, WORK_INDEX_OWED, WORK_VECTOR, encode_row_key, vector_key};
use core_people::{PersonId, PersonKind};
use core_rows::store::{Draft, Indexed, KindDecl, RowKey, Shape, View};
use core_run::TryState;
use core_schedule::{ArmedBy, Arming, DueItem, DueKey, DueRow, InForce, Trigger};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const P: Purpose = Purpose::new("test.g7_tick");

const TRIAL_JOB: Name = Name::new("gate.trial_tick_job");
/// A job a person arms under a power no holder here holds.
const TRIAL_PERSON_JOB: Name = Name::new("gate.trial_person_job");
const TRIAL_ARM_POWER: Name = Name::new("gate.trial_arm");
const TRIAL_RETRIED: Name = Name::new("gate.trial_retried_job");
const TRIAL_FAILS: Name = Name::new("gate.trial_fails");
/// One row per occurrence a firing served, its body the number of firings (the test's counter).
const KIND_RAN: Name = Name::new("gate.trial_ran");
/// A row a parked try waits for.
const KIND_NOTE: Name = Name::new("gate.trial_note");
const KIND_MEMO: Name = Name::new("gate.trial_memo");

fn id(text: &str) -> Id {
    Id::of(P, &[text.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("world"))
}

fn ada() -> Holder {
    Holder::person(PersonId(id("ada")))
}

fn test_tables() -> core_pack::Tables {
    let mut d = crate::tables::core_decl().unwrap();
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

// Drain the initial rebuild before installing trial kinds. The change cuts the feed
// (store-20), so only FEED_GAP is expected while the reader catches up.
fn gate_with(joined: bool) -> Gate {
    let mut g = OpenArgs::new(
        StoreAt::InMemory,
        core_secret::Keystore::in_memory(),
        times(0),
    )
    .start(Start::NoRootYet)
    .first_person("Ada")
    .open()
    .unwrap();
    quiet(&tick(&mut g, 0));
    let tables = test_tables();
    commit::set_kinds(&mut g, &tables.kinds).expect("the test's kinds are handed to the Store");
    g.tables = Arc::new(tables);
    let resync = tick(&mut g, 0);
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

fn own(g: &Gate) -> Id {
    g.copy.storage
}

fn write(g: &mut Gate, batch: Batch, at: u64) {
    let call = CallId(id(&format!("write {}", g.seq())));
    let mut plan = crate::open::plan_of(
        call,
        Name::new("gate.trial_write"),
        ada(),
        Origin::Host,
        ReceiptEnd::Applied,
        batch,
    );
    plan.header.place = place();
    commit::commit_at(g, plan, times(at)).expect("the test's rows land");
}

/// The test's core job: one more firing counted on the row of the occurrence it serves.
fn trial_move(g: &mut Gate, item: &DueItem, _times: Times) -> Result<CoreMove, Refusal> {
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

fn arm(g: &mut Gate, job: Name, subject: Option<Id>, trigger: Option<Trigger>, arming: Arming) {
    let decl = g.tables.jobs.get(&job).unwrap();
    let batch = core_schedule::arm(
        &g.store.snapshot(),
        decl,
        subject,
        trigger,
        &InForce::new(),
        &arming,
    )
    .unwrap();
    write(g, batch, arming.now.0);
}

fn arm_trial(g: &mut Gate, job: Name, subject: Option<Id>, copy: Id) -> DueKey {
    let arming = Arming {
        now: Moment(0),
        place: place(),
        this_copy: copy,
        armed_by: None,
    };
    arm(g, job.clone(), subject, None, arming);
    DueKey::new(job, subject)
}

fn arm_here(g: &mut Gate, job: Name) -> DueKey {
    let copy = own(g);
    arm_trial(g, job, None, copy)
}

fn arm_under_missing_grant(g: &mut Gate) {
    let actor = ArmedBy {
        who: ada().id,
        grant: Some(id("a grant that does not stand")),
        by_arming_power: false,
    };
    let arming = Arming {
        now: Moment(0),
        place: place(),
        this_copy: own(g),
        armed_by: Some(actor),
    };
    arm(g, TRIAL_JOB, None, None, arming);
}

fn due_row(g: &Gate, key: &DueKey) -> DueRow {
    let row = g.store.snapshot().get(&key.row_key()).unwrap();
    DueRow::from_row(&row).unwrap()
}

fn occurrence(g: &Gate, key: &DueKey, when: u64) -> Option<core_run::WorkRow> {
    let work = core_run::work_of_occurrence(key, Moment(when));
    core_run::read_work(&g.store.snapshot(), work)
}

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

#[test]
fn every_job_the_core_declares_has_a_move_and_every_move_a_declaration() {
    let core = crate::tables::core_declaration(&core_pack::declaration_part().verbs);
    let jobs = jobs_here(&gate(), CORE_JOBS);
    for job in &core.jobs {
        assert!(
            CORE_JOBS.iter().any(|c| c.job == job.name),
            "no move for {}",
            job.name
        );
    }
    for entry in CORE_JOBS {
        let declared = core.jobs.iter().any(|j| j.name == entry.job);
        assert_ne!(
            declared,
            entry.declare.is_some(),
            "{} must have one declaration",
            entry.job
        );
        let job = jobs.get(&entry.job).expect("the job may run here");
        assert!(
            entry.taken_again && job.may_be_taken_again,
            "{} must allow retries",
            entry.job
        );
    }
}

struct Fixed;
impl Embedder for Fixed {
    fn embed(&self, _text: &str) -> Option<Vec<f32>> {
        Some(vec![0.6, 0.8])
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
    let generation = id("fixed-embedder-gen");
    let link = test_link(ChannelKind::InProcess, move || {
        (vault, generation, ChannelKind::InProcess)
    });
    assert!(g.bind_index_embedder(embedder.clone(), link));
    embedder
}

fn writer(ms: u64) -> core_rows::memory::WriteContext {
    use core_rows::memory::{WriteContext, Writer, WriterClass};
    WriteContext {
        writer: Writer {
            id: ada().id,
            class: WriterClass::Human,
        },
        at: Moment(ms),
    }
}

fn memo(g: &mut Gate, at: u64) -> RowKey {
    let kind = g.tables.kinds.get(&KIND_MEMO).unwrap();
    let cx = writer(at);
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
        core_memory::put_record(&g.store.snapshot(), kind, &cx, new).expect("a record");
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

fn settled(g: &mut Gate, row: AskRow, at: u64) {
    let ask = row.id;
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

// GA18: a waiting ask spends no approval.
#[test]
fn an_ask_that_still_waits_keeps_its_marker_and_calls_nothing() {
    let mut g = gate();
    settled(
        &mut g,
        ask_row(AskId(id("still open")), AskState::Open, None),
        1,
    );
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
    let mut keys = [id("settled one"), id("settled two")];
    keys.sort_by_key(|id| id.to_stored());
    let [go, erase] = keys;
    for (ask, held, class, ms) in [
        (go, "held go", core_checkin::classes::REVERSIBLE_WORK, 1),
        (erase, "held erase", core_checkin::classes::ERASE, 2),
    ] {
        let mut row = ask_row(AskId(ask), AskState::Answered, Some(Reply::ApproveOnce));
        row.act.held_act = id(held);
        row.act.class = class;
        settled(&mut g, row, ms);
    }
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

#[test]
fn sc_6_a_due_core_job_runs_once_as_a_run_and_has_a_next_due_time() {
    let mut g = gate();
    let key = arm_here(&mut g, TRIAL_JOB);
    assert_eq!(due_row(&g, &key).due_at(), Moment(0));
    quiet(&tick(&mut g, 10));
    assert_eq!(firings(&g), [(0, 1)]);
    let row = due_row(&g, &key);
    assert_eq!(row.started_at(), None);
    assert_eq!(row.finished_at(), Some(Moment(10)));
    assert_eq!(row.next_due(), Moment(100));
    assert!(core_schedule::index_faults(&g.store.snapshot()).is_empty());
    let first = occurrence(&g, &key, 0).unwrap();
    assert_eq!(first.outcome(), Some(&core_run::WorkOutcome::Done));
    assert!(occurrence(&g, &key, 100).is_none());
    let report = tick(&mut g, 50);
    quiet(&report);
    assert_eq!(firings(&g), [(0, 1)]);
    assert_eq!(report.next_wake, Some(Moment(100)));
    quiet(&tick(&mut g, 100));
    assert_eq!(firings(&g), [(0, 1), (100, 1)]);
    assert_eq!(due_row(&g, &key).next_due(), Moment(200));
}

#[test]
fn sc_7_a_core_armed_firing_whose_armer_grant_no_longer_stands_runs_nothing() {
    let mut g = gate();
    arm_under_missing_grant(&mut g);
    tick(&mut g, 10);
    assert!(firings(&g).is_empty());
}

#[test]
fn sc_7_a_person_armed_firing_whose_armer_holds_no_power_runs_nothing() {
    let mut g = gate();
    let actor = ArmedBy {
        who: ada().id,
        grant: None,
        by_arming_power: true,
    };
    let arming = Arming {
        now: Moment(0),
        place: place(),
        this_copy: own(&g),
        armed_by: Some(actor),
    };
    arm(
        &mut g,
        TRIAL_PERSON_JOB,
        None,
        Some(Trigger::At(Moment(0))),
        arming,
    );
    tick(&mut g, 10);
    assert!(firings(&g).is_empty());
}

#[test]
fn a_hold_whose_paid_read_may_have_been_paid_is_not_given_back_on_grant_loss() {
    use core_line::{Cap, HeldFor, HoldAnswer, HoldRequest, HoldState, LineSpec, Unit, UnitClass};
    let mut g = gate();
    arm_under_missing_grant(&mut g);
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
    let here = crate::effect::this_machine(&g);
    let (line, batch) =
        core_line::open_line(&g.store.snapshot(), &here, &spec, id("the firing's line"))
            .expect("a line opens");
    write(&mut g, batch, 1);
    let here = crate::effect::this_machine(&g);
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
        due_row(&g, &DueKey::new(TRIAL_JOB, None)).failures(),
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

#[test]
fn an_owed_purge_lands_at_tick_and_is_not_only_cleared() {
    use core_memory::words::WORK_ERASE_PURGE;
    let mut g = gate();
    let row = memo(&mut g, 1);
    let (_, batch) = core_memory::erase_begin(&g.store.snapshot(), &writer(2), &row).unwrap();
    write(&mut g, batch, 2);
    assert_eq!(g.store.markers(&WORK_ERASE_PURGE).len(), 1);
    tick(&mut g, 3);
    assert!(g.store.snapshot().get(&row).is_none());
    assert!(g.store.markers(&WORK_ERASE_PURGE).is_empty());
}

#[test]
fn ga_10_on_a_copy_that_has_not_joined_a_due_row_of_the_image_is_not_claimed_and_index_work_drains()
{
    let mut g = gate_with(false);
    let image = arm_trial(&mut g, TRIAL_JOB, None, id("the image's copy"));
    let copy = own(&g);
    let local = arm_trial(&mut g, TRIAL_JOB, Some(id("join work")), copy);
    index_marker(&mut g, "a", 1);
    quiet(&tick(&mut g, 10));
    let row = due_row(&g, &image);
    assert_eq!(row.started_at(), None);
    assert_eq!(row.finished_at(), None);
    assert_eq!(row.next_due(), Moment(0));
    assert_eq!(due_row(&g, &local).finished_at(), Some(Moment(10)));
    assert_eq!(firings(&g), [(0, 1)]);
    assert!(occurrence(&g, &image, 0).is_none());
    assert!(g.store.markers(&WORK_INDEX_OWED).is_empty());
    g.copy.joined = true;
    tick(&mut g, 20);
    assert_eq!(due_row(&g, &image).finished_at(), Some(Moment(20)));
}

#[test]
fn a_core_job_with_no_move_fails_its_try_and_the_occurrence_ends_without_a_back_off() {
    let mut g = gate();
    let key = arm_here(&mut g, TRIAL_JOB);
    let report = g.tick(times(10), TickBudget::default());
    assert!(
        report.refused.iter().any(|r| r.word == words::NO_CORE_MOVE),
        "{:?}",
        report.refused
    );
    let row = due_row(&g, &key);
    assert_eq!(row.started_at(), None);
    assert_eq!(row.next_due(), Moment(100));
    quiet(&g.tick(times(20), TickBudget::default()));
}

#[test]
fn sc_9_a_job_taken_again_backs_off_and_its_next_firing_is_the_same_works_next_try() {
    let mut g = gate();
    let key = arm_here(&mut g, TRIAL_RETRIED);
    let mut at = Moment(10);
    for n in [1, 2] {
        let report = tick(&mut g, at.0);
        assert_eq!(report.refused.len(), 1, "{:?}", report.refused);
        assert_eq!(report.refused[0].word, TRIAL_FAILS);
        let row = due_row(&g, &key);
        assert_eq!(row.failures(), n);
        assert_eq!(row.next_due(), Moment(0), "keep the same occurrence");
        assert!(row.due_at() > at);
        let work = occurrence(&g, &key, 0).unwrap();
        assert_eq!(work.tries(), n);
        assert_eq!(work.outcome(), None);
        at = row.due_at();
        quiet(&tick(&mut g, at.0 - 1));
    }
}

fn trial_work(g: &Gate, name: &str) -> core_run::NewWork {
    local_work(
        g,
        Name::new("gate.trial_work"),
        core_run::WorkId(id(name)),
        place(),
    )
}

fn claimed_try(
    g: &mut Gate,
    new: core_run::NewWork,
    boot: Id,
    lease: u64,
    started: bool,
) -> core_run::TryId {
    let here = due::run_here(g, Moment(1));
    let holder = core_run::Holder::worker(MachineId(g.machine), id("worker"), boot);
    let (try_id, batch) =
        core_run::enqueue(&g.store.snapshot(), &here, new, lease).expect("enqueued");
    write(g, batch, 1);
    let claim = if started {
        core_run::claim_and_start
    } else {
        core_run::claim_under_grant
    };
    let batch = claim(
        &g.store.snapshot(),
        &here,
        try_id,
        holder,
        lease,
        true,
        None,
    )
    .unwrap();
    write(g, batch, 1);
    let state = core_run::read_try(&g.store.snapshot(), try_id)
        .unwrap()
        .state();
    assert_eq!(
        state,
        if started {
            TryState::Running
        } else {
            TryState::Claimed
        }
    );
    try_id
}

#[test]
fn rn_4_a_lapsed_claim_closes_and_an_unconfirmed_try_is_never_started_again_by_itself() {
    let mut g = gate();
    // Both of a kind that may not be taken again; one never started, one started.
    let boot = g.boot;
    let never = trial_work(&g, "never started");
    let never = claimed_try(&mut g, never, boot, 50, false);
    let began = trial_work(&g, "started");
    let began = claimed_try(&mut g, began, boot, 50, true);
    let state = |gate: &Gate, id| {
        core_run::read_try(&gate.store.snapshot(), id)
            .unwrap()
            .state()
    };
    quiet(&tick(&mut g, 30));
    assert_eq!(state(&g, never), TryState::Claimed, "before lease expiry");
    quiet(&tick(&mut g, 100));
    assert_eq!(state(&g, never), TryState::Closed, "unstarted claim lapses");
    assert_eq!(
        state(&g, began),
        TryState::Unconfirmed,
        "may already have sent"
    );
    let seq = g.seq();
    quiet(&tick(&mut g, 200));
    assert_eq!(
        state(&g, began),
        TryState::Unconfirmed,
        "never restarts itself"
    );
    assert!(
        g.seq() <= seq + 1,
        "and nothing more is written for it (at most the feed's acknowledgement)"
    );
}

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
    arm_here(&mut g, TRIAL_JOB);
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

/// Beside a hand-over (`Gate::slice_what_is_due`): each tick fires one thing at least even when its slice is over at once,
/// goes on behind it in the next, and says that more is left until all had their turn.
#[test]
fn beside_a_hand_over_a_tick_fires_one_thing_at_least_and_goes_on_behind_it() {
    let mut g = gate();
    let copy = own(&g);
    for subject in [b"1", b"2", b"3"] {
        arm_trial(&mut g, TRIAL_JOB, Some(Id::of(P, &[subject])), copy);
    }
    let fired = |g: &Gate| -> u32 { firings(g).iter().map(|(_, times)| times).sum() };
    g.slice_what_is_due(Some(std::time::Duration::ZERO));
    for n in 1..=3 {
        let report = tick_with(&mut g, times(9 + n), TickBudget::default(), TRIAL_JOBS);
        quiet(&report);
        assert_eq!(u64::from(fired(&g)), n);
        assert_eq!(report.more, n < 3);
    }
    assert!(g.due_goes_on.is_none());
}

#[test]
fn a_stop_asked_of_a_try_this_process_holds_is_confirmed_and_its_marker_cleared() {
    let mut g = gate();
    let boot = g.boot;
    let cancel = trial_work(&g, "to cancel");
    let try_id = claimed_try(&mut g, cancel, boot, 1_000_000, true);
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
    let tr = core_run::read_try(&g.store.snapshot(), try_id).unwrap();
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
    let key = arm_here(&mut g, TRIAL_JOB);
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
    let mut new = trial_work(&g, "stood down work");
    new.kind = new.kind.may_be_taken_again();
    new.named.insert(peer);
    new.started_under.act = id("stood down act");
    let work = new.work;
    let try_id = claimed_try(&mut g, new, id("earlier boot"), 50, true);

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
    let work_draft = taken
        .wants
        .into_iter()
        .find_map(|w| match w {
            core_rows::store::Want::Put(d) if d.key == work_key => Some(d),
            _ => None,
        })
        .expect("take_over writes WorkRow");
    write(&mut g, Batch::new().put(work_draft), 100);

    let report = tick(&mut g, 100);
    quiet(&report);
    let tr = core_run::read_try(&g.store.snapshot(), try_id).unwrap();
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

fn open_tick_machine(dir: &tempfile::TempDir, ms: u64, start: Start) -> Gate {
    let (folder, name) = match start {
        Start::Joining => ("peer", ""),
        _ => ("home", "Ada"),
    };
    let path = dir.path().join(folder);
    std::fs::create_dir_all(&path).unwrap();
    let decl = tick_pack();
    let body = verbs(decl.pin(), |call| {
        if *call.verb == STEP || *call.verb == ONCE {
            core_pack_api::WorkTry::read(call.input)?;
        }
        Ok(core_pack_api::Answer::default())
    });
    disk(&path, start, ms)
        .first_person(name)
        .compiled(vec![decl])
        .bodies(vec![Arc::new(body)])
        .open()
        .unwrap()
}

fn paired_tick_machines(dir: &tempfile::TempDir) -> (Gate, Gate) {
    use crate::core_body::part_b::machine::{ResidenceArgs, SET_RESIDENCE};
    use core_machine::pairing::LinkAnswer;
    use proofs_host::openings::plain;
    let mut home = open_tick_machine(dir, 1, Start::OwnersKey);
    let input = core_pack_api::ActInput {
        args: tick_pack().encode(),
        ..Default::default()
    };
    done(owner(&mut home, core_pack::verbs::INSTALL, input, 2));
    home.tick(times(3), TickBudget::default());
    let mut peer = open_tick_machine(dir, 4, Start::Joining);
    let answer = LinkAnswer {
        owner: home.first_person().unwrap(),
        class: core_machine::MachineClass::Yours,
    };
    pair(&mut home, &mut peer, Some(answer), 5);
    let copy = ResidenceArgs {
        machine: MachineId(peer.machine),
        level: core_machine::ResidenceLevel::FullCopy,
    };
    done(owner(&mut home, SET_RESIDENCE, plain(&copy), 8));
    let sync = crate::receive::exchange_until_quiet(&mut home, &mut peer, times(9), 10);
    assert!(sync.quiet);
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
    arm(
        g,
        key.job.clone(),
        key.subject,
        Some(Trigger::At(Moment(at))),
        arming,
    );
    key
}

#[test]
fn p02_tick_every_machine_job_and_lapse_run_on_paired_non_home_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut peer = paired_tick_machines(&dir).1;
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
    let mut peer = paired_tick_machines(&dir).1;
    let over = queue_tick_work(&mut peer, STEP, "over", 20);
    let here = due::run_here(&peer, Moment(21));
    let batch = core_run::cancel(&peer.store.snapshot(), &here, over).unwrap();
    write(&mut peer, batch, 21);
    assert!(core_run::pack_work_left_behind(&peer.store.snapshot(), over).is_some());
    let local = queue_tick_work(&mut peer, STEP, "local", 22);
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

    let interrupted = queue_tick_work(&mut peer, STEP, "interrupted", 24);
    run_steps(
        &mut peer,
        times(25),
        TickBudget::default(),
        CORE_JOBS,
        Some(b"work started"),
    );
    let ready = queue_tick_work(&mut peer, STEP, "not started", 26);
    let before = core_run::open_try_of(&peer.store.snapshot(), interrupted).unwrap();
    assert_eq!(before.state(), TryState::Running);
    drop(peer);
    let mut peer = open_tick_machine(&dir, 27, Start::Joining);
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

    let mut home = open_tick_machine(&dir, 21, Start::NoRootYet);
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
