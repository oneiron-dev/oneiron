//! Step 3 of the tick: what is due (step 2, 4.4 `tick`; step 3, 1.12 and 1.14; DESIGN.md 3.14,
//! 3.15; SC-1 to SC-9, RN-1 to RN-10).
//!
//! For each due row, in due order (SC-3), as far as the budget goes:
//! 1. its job's declaration from [`jobs_here`] (the tables' jobs that run here, PK-4, with the
//!    core's own table of jobs laid over them: the declarations the core lacks, and "may be taken
//!    again"); a row of a job nobody declares here is left alone;
//! 2. past its window: Schedule's `lapse`, one line in the report, it never runs (SC-3);
//! 3. may it be claimed here (`core_run::may_claim_here`: in the vault, the home machine for a
//!    job wanted once, nothing that came with the image on a copy that has not joined, GA-10);
//! 4. commit A: Schedule's `start` and Run's claim, one batch in that order (`claim_due`);
//! 5. commit B: Run's `start`, "started" in the journal before the work exists (RN-1), with the
//!    armer's Grant looked up again (SC-7, RN-10): gone, the try is closed as revoked;
//! 6. the firing as an act: a job that is a pack's verb through `call::run` with `Origin::Job`
//!    ("each occurrence is judged again when it fires"); a core job that is not a verb by its
//!    notion's own move from [`CORE_JOBS`] (commit C);
//! 7. commit D: Run's `end` (done, or failed with the refusal's word), or `park` on a held act;
//! 8. then, for every due row whose start marker is written, Run's answer to the Schedule
//!    (`answer_for_schedule`, `schedule_answer_batch`): `finish` with the next due time, `fail`
//!    with the back-off, `refuse`, or wait (schedule-4). This also closes what a crash or an
//!    earlier tick left started.

use super::{CoreCommit, PURPOSE_TICK, Pass, land, words};
use crate::types::{CallAnswer, CallId, CallReq, Origin, Times};
use crate::Gate;
use core_base::fingerprint::Id;
use core_grant::{GrantId, GrantState};
use core_machine::MachineId;
use core_base::register::{Name, Refusal, Register, RegisterBuilder};
use core_run::{EndHow, TryRef, WaitFor, WorkId};
use core_decls::schedule::JobDecl;
use core_schedule::{DueItem, DueKey, InForce, ThisCopy, Verdict};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Marker, RowKey, View};
use core_vault::SignedAct;

opened! {
/// What a core job's move answers: the rows it writes, the signed acts it appends, and the markers
/// it clears, all in the commit of the firing's act (commit C). Empty: nothing was left to do.
#[derive(Default)]
pub struct CoreMove {
    pub batch: Batch,
    pub acts: Vec<SignedAct>,
    pub clear: Vec<Marker>,
}
}

impl CoreMove {
    pub fn batch(batch: Batch) -> CoreMove {
        CoreMove { batch, ..CoreMove::default() }
    }

    fn is_empty(&self) -> bool {
        self.batch.wants.is_empty() && self.batch.expects.is_empty() && self.acts.is_empty() && self.clear.is_empty()
    }
}

opened! {
/// One of the core's jobs that is not a verb: the job's name, what it is, its declaration when the
/// core's declaration does not hold it yet, whether it may be taken again, and the notion's own
/// move that runs it. The move reads the newest snapshot and answers like a body.
pub struct CoreJob {
    pub job: Name,
    /// Read by the tests and the notes: which notion's move runs the job.
    #[cfg_attr(not(test), allow(dead_code))]
    pub what: &'static str,
    /// The job's declaration, for a job of a notion below Schedule that cannot declare one
    /// (People, Memory). `None`: the core's declaration holds it (`tables::core_declaration`).
    pub declare: Option<fn() -> JobDecl>,
    /// "May be taken again" (step 3, 1.14; RN-5): laid over the declaration, whoever made it.
    pub taken_again: bool,
    pub run: fn(&mut Gate, &DueItem, Times) -> Result<CoreMove, Refusal>,
}
}

opened! {
/// The core's jobs that are not verbs, by name. Every job the core declares is here, and the jobs
/// of notions that cannot declare one, with their declarations.
///
/// Every one of them may be taken again: each does nothing outside the vault but a commit in the
/// Store (Check-in's moves, Memory's sweep, People's two), or sends to the vault's own machines
/// what they take in twice as once (Replica's retry: RP-2). Step 3, 1.14 lets such a kind declare
/// it ("when it does nothing outside the vault"), and C12 requires it of a job wanted once.
// CHOICE[C12]: the core's own jobs are declared "may be taken again"; a crash between the claim and the end makes a next try, not a lost occurrence.
// TRIAL[gate-j2-1]: Check-in's and Replica's jobs are declared with `JobDecl::new` (not taken again) in their crates and no Gate module may change them; built: this table lays "may be taken again" over their declarations for the tick, so the claim's work row carries it.
pub const CORE_JOBS: &[CoreJob] = &[
    CoreJob {
        job: core_checkin::JOB_RUNG_WAIT,
        what: "Check-in: a rung's wait ran out; on_due climbs, holds or goes ahead, never a yes (CK-3)",
        declare: None,
        taken_again: true,
        run: checkin_on_due,
    },
    CoreJob {
        job: core_checkin::JOB_CUTOFF,
        what: "Check-in: the asker's cutoff came; on_due lets the ask go",
        declare: None,
        taken_again: true,
        run: checkin_on_due,
    },
    CoreJob {
        job: core_checkin::JOB_WINDOW,
        what: "Check-in: a delay window ended; on_due settles by the proof of delay, or holds on an objection",
        declare: None,
        taken_again: true,
        run: checkin_on_due,
    },
    CoreJob {
        job: core_replica::path::JOB_RETRY_EXCHANGE,
        what: "Replica: an exchange with a peer tried again; units_for the peer sent through the path port",
        declare: None,
        taken_again: true,
        run: replica_retry_exchange,
    },
    CoreJob {
        job: super::erase::JOB_ERASE_SWEEP,
        what: "Memory: the old carriers of this machine swept (the Store's log compacted), then sweep_done and this machine's confirmation",
        declare: None, // the core's declaration holds it since the join (tables.rs)
        taken_again: true,
        run: super::erase::sweep,
    },
    CoreJob {
        job: super::people_jobs::JOB_INVITATION_END,
        what: "People: an invitation's end came; run_out closes it",
        declare: None, // the core's declaration holds it since the join (tables.rs)
        taken_again: true,
        run: super::people_jobs::invitation_end,
    },
    CoreJob {
        job: super::people_jobs::JOB_WAY_BACK_LANDING,
        what: "People: the wait of a way back in by sign-in ended; land_way_back, signed by this machine's key",
        declare: None, // the core's declaration holds it since the join (tables.rs)
        taken_again: true,
        run: super::people_jobs::way_back_landing,
    },
];
}

/// The jobs that may run here: the tables' (`tables::jobs_for_schedule`: the core's and those of
/// packs that run here, PK-4), with `core_jobs` laid over them: a job the core declares and the
/// table marks "may be taken again" is so for the tick; a job the table declares and the tables do
/// not is added under the core.
pub(crate) fn jobs_here(gate: &Gate, core_jobs: &[CoreJob]) -> Register<JobDecl> {
    let base = crate::tables::jobs_for_schedule(&gate.tables, &gate.verbs);
    let mut b = RegisterBuilder::new("job");
    for d in base.iter() {
        let mut decl = d.what.clone();
        if d.owner == core_pack::CORE && core_jobs.iter().any(|c| c.job == d.name && c.taken_again) {
            decl.may_be_taken_again = true;
        }
        b.declare(&d.owner, d.name.clone(), decl).expect("the jobs come from one closed register");
    }
    for c in core_jobs {
        let Some(declare) = c.declare else { continue };
        if base.contains(&c.job) {
            continue;
        }
        let mut decl = declare();
        decl.may_be_taken_again |= c.taken_again;
        // A name the tables hold already was skipped above; two entries of one table never share a name.
        let _ = b.declare(&core_pack::CORE, c.job.clone(), decl);
    }
    b.close()
}

pub(super) fn arm_jobs_in_force(
    gate: &Gate,
    pass: &Pass<'_>,
) -> Result<(Batch, Vec<Refusal>), Refusal> {
    let view = gate.store.snapshot();
    let jobs = jobs_here(gate, pass.core_jobs);
    arm_jobs(gate, &view, &jobs, pass.times.recording, home_in_force(gate, &view))
}

/// A refused job must not keep its siblings from being armed. On open
/// the view includes pending settings, so it cannot be read from the Gate.
pub(crate) fn arm_jobs(
    gate: &Gate,
    view: &dyn View,
    jobs: &Register<JobDecl>,
    now: Moment,
    home: bool,
) -> Result<(Batch, Vec<Refusal>), Refusal> {
    let in_force = in_force_at_vault(gate, view, jobs.iter().map(|j| &j.what))?;
    Ok(core_schedule::arm_jobs_in_force_best_effort_with_zones(
        view,
        jobs,
        &in_force,
        &vault_arming(gate, now),
        home,
        &gate.known_zones,
    ))
}

/// The values in force at the vault of the keys `jobs` name (cadence, lapse window, switch, what a call reads); a key
/// the tables do not declare is left out, and Schedule then reads the job that needs it as off or refuses it.
fn in_force_at_vault<'a>(gate: &Gate, view: &dyn View, jobs: impl Iterator<Item = &'a JobDecl>) -> Result<InForce, Refusal> {
    let keys = &gate.tables.keys;
    let mut in_force = InForce::new();
    for key in jobs.flat_map(JobDecl::keys) {
        if keys.get(&key).is_some() {
            let v = core_setting::value_in_force(view, keys, &key, &core_setting::ReadAt::vault())?;
            in_force.insert(key, v.value);
        }
    }
    Ok(in_force)
}

/// The core's arming of a job about nothing, at the vault's own level, by this copy.
fn vault_arming(gate: &Gate, now: Moment) -> core_schedule::Arming {
    core_schedule::Arming { now, place: crate::open::vault_place(), this_copy: gate.copy.storage, armed_by: None }
}

/// Need COACH-JOB-SWITCH, once a tick before what is due is read: the rows of a job switched off are disarmed and a
/// job switched on is armed, in one commit of the core's. Only the switched jobs' keys are read: no body is called
/// and no wake is paid to learn a switch.
fn follow_switches(gate: &mut Gate, pass: &mut Pass<'_>, jobs: &Register<JobDecl>) {
    if jobs.iter().all(|j| j.what.switch.is_none()) {
        return;
    }
    let view = gate.store.snapshot();
    let switched = jobs.iter().map(|j| &j.what).filter(|j| j.switch.is_some());
    let in_force = match in_force_at_vault(gate, &view, switched) {
        Ok(in_force) => in_force,
        Err(r) => return pass.refuse(r),
    };
    let (batch, refused) = core_schedule::follow_switches_with_zones(
        &view,
        jobs,
        &in_force,
        &vault_arming(gate, pass.times.recording),
        home_in_force(gate, &view),
        &gate.known_zones,
    );
    drop(view);
    refused.into_iter().for_each(|r| pass.refuse(r));
    if batch.wants.is_empty() {
        return;
    }
    match land(gate, CoreCommit::new(gate, core_schedule::KIND_DUE, b"switches").batch(batch), pass.times) {
        Ok(done) => pass.landed(done),
        Err(r) => pass.refuse(r),
    }
}

/// THE one answer of the tick to "is this machine the home in force" (cards T13 and T26; RP-9): for
/// arming a job wanted once in the vault, for claiming it, and for Run's owed outcomes. Card T13: "a
/// job wanted once always has its machine: the machine that made the vault is the home until the
/// home moves". Where a home is picked (or the vault has no root and one machine), Replica's
/// hand-over of the home decides: not while this machine is frozen in a hand-over it began, nor
/// before it adopted one that goes to it. With no pick, Machine's `effective_home`: the machine
/// that made the vault, while it is in, and no other machine.
// TRIAL[join-T26-frozen-home]: a hand-over that the machine that made the vault began BEFORE any pick is not read here: Replica's `home_work_allowed` takes "is the home" from the pick alone; once it reads Machine's `effective_home`, this function is its one call.
pub(crate) fn home_in_force(gate: &Gate, view: &dyn View) -> bool {
    // A copy brought back from an image is no home before its join, whatever it is called.
    if !gate.copy.joined {
        return false;
    }
    let me = MachineId(gate.machine);
    let machines = &gate.folded.machine;
    if machines.home().is_some() {
        return core_replica::copies::home_work_allowed(view, machines, me);
    }
    machines.effective_home() == Some(me)
}

opened! {
/// [`home_in_force`] as Run takes it.
pub fn run_home(gate: &Gate, view: &dyn View) -> core_run::Home {
    if home_in_force(gate, view) { core_run::Home::ThisMachine } else { core_run::Home::NotThisMachine }
}
}

opened! {
pub fn this_copy(gate: &Gate) -> ThisCopy {
    ThisCopy { id: gate.copy.storage, joined: gate.copy.joined }
}
}

opened! {
pub fn run_here(gate: &Gate, now: Moment) -> core_run::Here {
    core_run::Here { machine: MachineId(gate.machine), copy: gate.copy, now }
}
}

opened! {
/// The worker of this boot that holds the tries the tick claims (RN-9 tells them from an earlier
/// process's by the boot).
pub fn worker(gate: &Gate) -> core_run::Holder {
    let id = Id::of(PURPOSE_TICK, &[b"worker", &gate.boot.to_stored()]);
    core_run::Holder::worker(MachineId(gate.machine), id, gate.boot)
}
}

/// Step 3.
// CHOICE[C46]: on a copy that has not joined, tick claims no work that came with the image; the copy's own rows run.
// TRIAL[gate-g7-tick-16]: Replica's `may_run(Claim)` refuses every claim on a copy that has not joined, the join's own retry included; Schedule and Run leave out only what came with the image (GA-10); built: theirs, and `may_run` is not asked for claims.
pub(super) fn run_due(gate: &mut Gate, pass: &mut Pass<'_>) {
    let jobs = jobs_here(gate, pass.core_jobs);
    follow_switches(gate, pass, &jobs);
    let items = core_schedule::due(&gate.store.snapshot(), pass.now(), &this_copy(gate));
    say_no_home_in_force(gate, pass, &jobs);
    let slice_ends = gate.due_slice.map(|slice| std::time::Instant::now() + slice);
    let goes_on = gate.due_goes_on.take();
    let first = goes_on.and_then(|key| items.iter().position(|item| item.key == key)).unwrap_or(0);
    // Those before it had their turn in the ticks before and are looked at again in the next.
    pass.report.more |= first > 0;
    let mut fired = false;
    for item in &items[first..] {
        let Some(job) = jobs.get(&item.key.job).cloned() else { continue };
        // A firing before this one may have disarmed this row (a settled ask disarms its other waits).
        if gate.store.snapshot().get(&item.key.row_key()).is_none() {
            continue;
        }
        if fired && slice_ends.is_some_and(|end| std::time::Instant::now() >= end) {
            pass.report.more = true;
            gate.due_goes_on = Some(item.key.clone());
            break;
        }
        if !pass.take() {
            break;
        }
        fired = true;
        fire_one(gate, pass, item, &job);
        if pass.stopped {
            return;
        }
    }
    answer_started(gate, pass);
}

/// Card T13: with no home in force (no pick that is in, and the machine that made the vault is
/// out) NOBODY is the home until a pick or a hand-over names one. A job wanted once in the vault
/// then waits on every machine (no machine arms it, no machine claims it), and each tick's report
/// says so with one word. A copy whose part names no machine yet (it has not taken the log in)
/// says nothing.
fn say_no_home_in_force(gate: &Gate, pass: &mut Pass<'_>, jobs: &Register<JobDecl>) {
    let machines = &gate.folded.machine;
    if machines.effective_home().is_some() || machines.everyone_in().is_empty() {
        return;
    }
    let waiting: Vec<&str> =
        jobs.iter().filter(|j| j.what.runs_on == core_decls::schedule::RunsOn::HomeMachine).map(|j| j.what.name.as_str()).collect();
    if !waiting.is_empty() {
        pass.refuse(Refusal::new(
            super::words::NO_HOME_IN_FORCE,
            format!("no machine is the home in force: the jobs wanted once in the vault wait for a pick of the home ({})", waiting.join(", ")),
        ));
    }
}

/// The commit of one firing's step: the job's name as the verb, at the place the Store keeps the
/// due row and the run's rows at (not where the firing is judged: that is `DueItem::location`), by this
/// machine for the core. No Grant is named on it: the armer's power is judged at Run's `start`
/// (SC-7) and, for a pack's verb, again by `call` itself, so a Grant taken back makes the try
/// revoked instead of a claim refused at every tick.
fn firing(gate: &Gate, item: &DueItem, step: &[u8]) -> CoreCommit {
    let mut subject = item.key.bytes();
    subject.extend_from_slice(&item.occurrence.0.to_be_bytes());
    subject.extend_from_slice(step);
    let mut c = CoreCommit::new(gate, item.key.job.clone(), &subject);
    c.place = item.place;
    c
}

/// What a body said its try was asked to read, as Run's value for the try's close
/// (`core_run::close_read`). The pack tells what was asked; what was read Run sums from the rows
/// the view served the try.
pub(super) fn asked_of(told: Vec<core_pack_api::AskedToRead>) -> Vec<core_run::Asked> {
    told.into_iter().map(|a| core_run::Asked { source: a.source, version: a.version, parts: a.parts }).collect()
}

/// After a firing's try closed: the rows of what its view served it are dropped, in a commit of
/// their own (Run takes them only for a closed try). Its read coverage was summed from them in the
/// close; a send's floor is frozen in its intent's own commit and nothing replays a try, so
/// nothing reads them any more. A try that was served nothing costs no commit.
pub(super) fn drop_served_of(gate: &mut Gate, pass: &mut Pass<'_>, try_id: core_run::TryId) {
    let view = gate.store.snapshot();
    if core_run::served(&view, try_id).is_empty() {
        return;
    }
    let need = core_run::ServedNeed { sends_unfrozen: 0, replay_until: None };
    let dropped = core_run::drop_served(&view, &run_here(gate, pass.now()), try_id, need);
    drop(view);
    let subject = [try_id.0.to_stored().as_slice(), b"served"].concat();
    match dropped.and_then(|batch| land(gate, CoreCommit::new(gate, core_run::KIND_TRY, &subject).batch(batch), pass.times)) {
        Ok(done) => pass.landed(done),
        Err(r) => pass.refuse(r),
    }
}

/// What the firing itself ended in.
enum Fired {
    Ended(EndHow),
    /// The firing's act was refused and did not land: its try ends as failed with the refusal's word, and the hold
    /// this tick took for it is given back in the try's closing commit.
    NotRun(Name),
    /// The act is held for an ask: the try waits for the held act's row to change.
    Parked(WaitFor),
}

fn fire_one(gate: &mut Gate, pass: &mut Pass<'_>, item: &DueItem, job: &JobDecl) {
    let now = pass.now();
    if item.verdict == Verdict::Lapse {
        lapse(gate, pass, item);
        return;
    }
    // Need G81: the row a body armed this job for no longer stands (deleted, erased): the arming ends, unfired.
    if item.about.as_ref().is_some_and(|about| gate.store.snapshot().get(about).is_none()) {
        return disarm_about(gate, pass, item);
    }
    // Need COACH-JOB-SWITCH: a job switched off where it fires never fires, whatever the tick's first pass landed; its
    // row ends. A switch that does not read refuses this firing and keeps the row: a failed read ends no arming.
    match switch_on_at(gate, &gate.store.snapshot(), job, item) {
        Ok(true) => {}
        Ok(false) => return disarm_about(gate, pass, item),
        Err(r) => return pass.refuse(r),
    }
    let here = run_here(gate, now);
    let holder = worker(gate);
    let view = gate.store.snapshot();
    // The one answer (card T13), handed to Run as a value: Run reads no home of its own.
    let home = run_home(gate, &view);
    let home_only = job.runs_on == core_decls::schedule::RunsOn::HomeMachine;
    if home_only
        && (home != core_run::Home::ThisMachine || gate.may_act_now(pass.times, None).is_err())
    {
        // Another Home, a hand-over or a reconnect fence means wait, not a failed firing.
        return;
    }
    if let Err(r) = core_run::may_claim_here(&view, item, job, here.machine, here.copy, &gate.folded.machine, home) {
        // Waiting for the join is a state, not a fault.
        if r.word != core_run::words::WAITS_FOR_JOIN {
            pass.refuse(r);
        }
        return;
    }
    // Need G22: a person's arming whose subject no longer stands, or whose job is no longer armed by a person, ends;
    // decided by the machine that may claim the firing, as its copy stands.
    let armer = armer_now(gate, item, job, pass.times);
    if armer == Armer::Gone {
        drop(view);
        return disarm_about(gate, pass, item);
    }
    let work = core_run::work_of_due(item);
    // One act per occurrence, whatever the try: a firing again after a crash or a failure is a
    // repeat of the same act (GA-3), so an act that landed before the crash is not done twice.
    // TRIAL[gate-j2-16]: the first builder made the act from the work and the count of failures, so a next try after a crash was a new act and ran its effect again; built: the occurrence's work alone (a refusal is not kept, so a failed act still runs again).
    let act = Id::of(PURPOSE_TICK, &[b"firing", &work.0.to_stored()]);
    // CHOICE[C12]: every scheduled firing claims a Run; Schedule's start and Run's claim land in one commit.
    let lease_ms = match super::lease_ms(gate) {
        Ok(ms) => ms,
        Err(r) => return pass.refuse(r),
    };
    // SC-7, asked before the hold: a firing whose armer lost the power takes no hold; its row is refused below. Need
    // G22: a person who armed the job must still hold the power that arms it and the power the firing is judged under.
    let grant_live = armer_grant_live(gate, item, now) && armer == Armer::Holds;
    // Card T17 and LN-4: a job declared paid takes its hold on the line of its place before its work is claimed, as
    // every paid act does; with no hold it does not fire, and the report says why.
    let paid = job.paid && grant_live;
    if paid {
        // Asked before the hold: what refuses the claim whatever the hold (the Schedule's start, the executor, a
        // person needed) refuses the firing here, and nothing is held for it. Run's own claim is asked with no
        // hold; of a firing that would go it refuses only the missing hold.
        let asked = core_run::DueStart { act, holder, lease_ms, hold: None, home };
        match core_run::claim_due_and_start(&view, &here, item, job, &gate.folded.machine, asked, true) {
            Err(r) if r.word != core_run::words::HOLD_NOT_HELD => return pass.refuse(r),
            _ => {}
        }
    }
    let hold = match paid.then(|| paid_hold(gate, item, job, act, work, pass.times)).transpose() {
        Ok(hold) => hold,
        // SC-7 as the door's judgement finds it (a pack's own job names no Grant in its row): the pack lost the
        // power. Nothing is held, the report says why, and the Schedule's row is refused as the Grant's loss. Need
        // G22: a declared call that is not the one the firing would make is refused the same way, not every tick.
        Err(r) if r.word == core_grant::words::MISSING_POWER || r.word == core_schedule::words::CALL_NOT_DECLARED => {
            pass.refuse(r);
            return refuse_row(gate, pass, item, act);
        }
        Err(r) => return pass.refuse(r),
    };
    if pass.stops_after(b"hold") {
        return;
    }
    let view = gate.store.snapshot();
    let start = core_run::DueStart { act, holder, lease_ms, hold: hold.as_ref().map(|h| &h.hold), home };
    // Commit A: the start marker, the claim and "started", before the work exists (Run's
    // `claim_due_and_start`, run-12: one commit where there were two).
    let claim = match core_run::claim_due_and_start(&view, &here, item, job, &gate.folded.machine, start, grant_live) {
        Ok(claim) => claim,
        // A paid job whose armer lost the power took no hold; Run names the Grant before the missing hold.
        Err(r) if r.word == core_run::words::GRANT_GONE => {
            drop(view);
            return refuse_row(gate, pass, item, act);
        }
        // Need G81: a body armed its job again for a due time that already fired for this row. Run keeps one piece
        // of work per job, row and due time, and it is over: the arming ends, with no firing and no loop.
        Err(r) if item.about.is_some() && r.word == core_run::words::HAS_OUTCOME => {
            drop(view);
            return disarm_about(gate, pass, item);
        }
        // No give-back here: Run's claim was asked on these rows before the hold, with the hold checked last, and
        // one tick is one writer, so a claim that goes before the hold goes after it (core-gate NOTES, P3-13).
        Err(r) => return pass.refuse(r),
    };
    drop(view);
    let c = firing(gate, item, b"claim").batch(claim.batch);
    match land(gate, c, pass.times) {
        Ok(done) => pass.landed(done),
        Err(r) => return pass.refuse(r),
    }
    if pass.stops_after(b"claim") || pass.stops_after(b"start") {
        return;
    }
    let view = gate.store.snapshot();
    let Some(fence) = core_run::read_try(&view, claim.try_id).map(|t| t.fence()) else {
        return pass.refuse(Refusal::new(core_run::words::NO_SUCH_TRY, "the try just claimed is not in the store"));
    };
    drop(view);
    let at = TryRef { try_id: claim.try_id, fence };
    let allowed = if home_only {
        gate.may_act_now(pass.times, Some(at))
    } else {
        core_run::fence_check(&gate.store.snapshot(), &here, at)
    };
    if let Err(r) = allowed {
        return pass.refuse(r);
    }
    // The firing, then commit D.
    // TRIAL[gate-g7-tick-18]: RN-6 wants the receipt of a try's end signed by the machine that ran it; the commit door's `Receipt` has no signature, so it is written unsigned.
    let (fired, asked) = fire(gate, pass, item, job, act, work);
    if pass.stops_after(b"act") {
        return;
    }
    let ended = !matches!(fired, Fired::Parked(_));
    // Need G81 and the owner's ruling "a Grant taken back ends a reserved job": a job a body armed whose firing was
    // refused for the power (the pack's own Grant no longer gives it) is disarmed once its try is closed.
    let power_gone = item.about.is_some() && matches!(&fired, Fired::NotRun(cause) if *cause == core_grant::words::MISSING_POWER);
    let view = gate.store.snapshot();
    let here = run_here(gate, pass.now());
    let close = |how| {
        let batch = if gate.known_zones.0.is_empty() {
            core_run::close_and_answer(&view, &here, at, &holder, how, &item.key, None)?.1
        } else {
            // Run's combined move knows no zones. Ask Run on its own end batch before
            // committing either half: even a rearming under the start marker can be civil.
            let mut over = crate::open::overlay::Overlay::new(&view);
            let end = over.take_in(core_run::end(&view, &here, at, &holder, how)?);
            let answer = core_run::answer_for_schedule(&over, work)?;
            match schedule_answer(&view, &item.key, here.now, answer, &gate.known_zones)? {
                Some(schedule) => end.and(schedule),
                None => end,
            }
        };
        core_run::close_read(&view, at.try_id, &asked, batch)
    };
    // Commit D: the try's end and the Schedule's answer in one (Run's `close_and_answer`); a
    // held act's try is parked and answered later (`answer_started`).
    let closing = match fired {
        Fired::Ended(how) => close(how),
        Fired::NotRun(cause) => close(EndHow::Failed { cause }).map(|batch| match give_back_taken(gate, &view, act, hold.as_ref()) {
            Ok(back) => batch.and(back),
            Err(r) => {
                pass.refuse(r);
                batch
            }
        }),
        Fired::Parked(waits_for) => core_run::park(&view, &here, at, waits_for),
    };
    drop(view);
    match closing {
        Ok(batch) => {
            let c = firing(gate, item, b"end").batch(batch);
            match land(gate, c, pass.times) {
                Ok(done) => {
                    pass.landed(done);
                    if ended {
                        drop_served_of(gate, pass, at.try_id);
                    }
                    if power_gone {
                        disarm_about(gate, pass, item);
                    }
                }
                Err(r) => pass.refuse(r),
            }
        }
        Err(r) => pass.refuse(r),
    }
}

/// Need G81 and COACH-JOB-SWITCH: the end of an arming with no firing (a body's row gone, a switch off): Schedule's
/// disarm, in a commit of its own.
fn disarm_about(gate: &mut Gate, pass: &mut Pass<'_>, item: &DueItem) {
    let disarmed = core_schedule::disarm(&gate.store.snapshot(), &item.key, pass.now());
    match disarmed.and_then(|batch| land(gate, firing(gate, item, b"disarm").batch(batch), pass.times)) {
        Ok(done) => pass.landed(done),
        Err(r) => pass.refuse(r),
    }
}

/// The try of a due job's firing that was held, once its held act is over (`markers::settle_one`):
/// woken by the held row's change (its one wait) and ended as the act ended, each in a commit of
/// the firing, so that Run's answer to the Schedule (`answer_started`) moves the job on. A try that
/// is no longer parked or running (lapsed, reclaimed, ended by an earlier tick) needs nothing.
// TRIAL[gate-j2-14]: no verb continues a woken try and the tick ended only the firings it ran to the end itself, so a held firing's try stayed running and its job never fired again; built: the tick that resumes or drops the held act wakes and ends its try. An executor's lease that ran out while the try was parked (RN-15, C52) makes Run refuse the wake: that try stays parked (the report says why).
pub(super) fn end_held_firing(gate: &mut Gate, pass: &mut Pass<'_>, work: WorkId, held: crate::types::HeldId, how: EndHow, asked: &[core_run::Asked]) {
    let lease_ms = match super::lease_ms(gate) {
        Ok(ms) => ms,
        Err(r) => return pass.refuse(r),
    };
    let view = gate.store.snapshot();
    let Some(latest) = core_run::read_work(&view, work).and_then(|w| w.latest().map(|t| t.id)) else { return };
    let Some(tr) = core_run::read_try(&view, latest) else { return };
    let here = run_here(gate, pass.now());
    let subject = |step: &[u8]| [work.0.to_stored().as_slice(), step].concat();
    if tr.state() == core_run::TryState::Parked {
        let signal = WaitFor::Row(crate::call::held_key(&held));
        let woken = core_run::wake_held_by(&view, &here, latest, &signal, lease_ms, worker(gate));
        drop(view);
        match woken {
            Ok(batch) => {
                let c = CoreCommit::new(gate, core_run::KIND_TRY, &subject(b"wake")).batch(batch);
                match land(gate, c, pass.times) {
                    Ok(done) => pass.landed(done),
                    Err(r) => return pass.refuse(r),
                }
            }
            Err(r) => return pass.refuse(r),
        }
    } else {
        drop(view);
    }
    let view = gate.store.snapshot();
    let Some(tr) = core_run::read_try(&view, latest) else { return };
    if tr.state() != core_run::TryState::Running {
        return;
    }
    let Some(holder) = tr.holder() else { return };
    let ended = core_run::end(&view, &here, tr.reference(), &holder, how).and_then(|batch| core_run::close_read(&view, latest, asked, batch));
    drop(view);
    match ended {
        Ok(batch) => {
            let c = CoreCommit::new(gate, core_run::KIND_TRY, &subject(b"end")).batch(batch);
            match land(gate, c, pass.times) {
                Ok(done) => {
                    pass.landed(done);
                    drop_served_of(gate, pass, latest);
                }
                Err(r) => pass.refuse(r),
            }
        }
        Err(r) => pass.refuse(r),
    }
}

/// SC-3: the occurrence came later than its job allows; it is dropped with one line in the report
/// and never runs.
fn lapse(gate: &mut Gate, pass: &mut Pass<'_>, item: &DueItem) {
    match core_schedule::lapse_with_zones(
        &gate.store.snapshot(),
        &item.key,
        pass.now(),
        &gate.known_zones,
    ) {
        Ok(batch) => {
            let c = firing(gate, item, b"lapse").batch(batch);
            match land(gate, c, pass.times) {
                Ok(done) => {
                    pass.landed(done);
                    pass.refuse(Refusal::new(
                        core_schedule::words::PAST_ITS_WINDOW,
                        format!("an occurrence of {} lapsed and did not run", item.key.job),
                    ));
                }
                Err(r) => pass.refuse(r),
            }
        }
        Err(r) => pass.refuse(r),
    }
}

/// SC-7, RN-10: the armer's Grant, looked up again as the work starts. A row the core armed, or
/// one armed with no Grant named, has nothing to look up.
fn armer_grant_live(gate: &Gate, item: &DueItem, now: Moment) -> bool {
    let Some(grant) = item.armed_by.and_then(|a| a.grant) else { return true };
    let id = GrantId(grant);
    let part = &gate.folded.grant;
    let standing = part.grant(&id).map(|(_, s)| s).or_else(|| part.own_data_grant(&id).map(|(_, s)| s));
    standing == Some(GrantState::Standing) && !core_grant::lapse_due(part, &id, now)
}

/// What a person's arming is worth at a firing (need G22).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Armer {
    /// The armer may: the firing goes on (or a row the core or a body armed, with nothing to look up here).
    Holds,
    /// The armer no longer holds a power or is no longer shown the subject: the firing lapses, nothing is called, and
    /// the row is refused (SC-7, C35) and kept: a Grant given again lets a later occurrence fire.
    Lapses,
    /// The arming is over: the subject's entity no longer stands (absent, deleted, erased at any stage), or the job is
    /// no longer armed by a holder of a power (a pack's upgrade made it the core's alone). The row ends, unfired, as
    /// G81's `disarm_about` ends a body's arming, so no id of an erased entity stays in a due row's key.
    Gone,
}

/// Need G22, asked at every firing of a row a person armed through `schedule.arm` (an armer, no row it is about) and
/// again before a held act of that firing goes on ([`held_firing_may_go`]): the job still declares that a holder of a
/// power arms it; the person still holds that power AND the power the firing is judged under
/// (`core_gate_read::judge::power_a_firing_is_judged_under`: a declared call's target's own), at the level the firing
/// is judged at, on the place's chain, as `schedule.arm` judged both; and the subject the arming named still stands and
/// is shown to them as they would read it at the row's place NOW (`subject_shown`). A firing acts with no more than
/// its armer could: the firing is the pack's act under the pack's own Grant, never under the armer's or an Owner's
/// other powers. SC-7's rows (armed by the core under a person's Grant, `by_arming_power` false) keep their own check,
/// `armer_grant_live`; a row the core or a body armed has nothing to look up here.
fn armer_now(gate: &Gate, item: &DueItem, job: &JobDecl, times: Times) -> Armer {
    let (Some(armer), None) = (item.armed_by, &item.about) else { return Armer::Holds };
    let core_decls::schedule::ArmBy::Power(power) = &job.arm_by else {
        // A job no longer armed by a person (a pack's upgrade): the person's earlier arming ends. A row the core armed
        // under a person's Grant (SC-7, `by_arming_power` false) keeps `armer_grant_live`.
        return if armer.by_arming_power { Armer::Gone } else { Armer::Holds };
    };
    let read = gate.read_state(times);
    if item.key.subject.is_some_and(|subject| !core_gate_read::judge::subject_stands(&read.snapshot, subject)) {
        return Armer::Gone;
    }
    let place = item.location.place().copied().unwrap_or_else(crate::open::vault_place);
    let reach = match item.location.place() {
        Some(place) => core_grant::Reach::At(*place),
        None => core_grant::Reach::Vault,
    };
    // The project's real chain, as `schedule.arm` judged it: a Grant at a parent project still reaches.
    // A chain that does not read lapses the firing: a failed read ends no arming.
    let Ok(chain) = chain_of(&read.snapshot, place) else { return Armer::Lapses };
    let person = core_decls::grant::Holder::person(armer.who);
    let f = &gate.folded;
    let holds = |power: &Name| {
        core_gate_read::judge::judge_with_table_max_hops(
            &read,
            &person,
            power,
            &reach,
            f.role_table(),
            &chain,
        )
        .into_result()
        .is_ok()
    };
    let target = gate.verbs.get(job.verb_called()).map(|row| &row.entry.decl);
    let fires_under = core_gate_read::judge::power_a_firing_is_judged_under(job, target);
    if !holds(power) || !fires_under.as_ref().is_some_and(holds) {
        return Armer::Lapses;
    }
    // The scope at the place the person armed it from (the row's own place), as `schedule.arm` judged the subject.
    let shown = item.key.subject.is_none_or(|subject| {
        core_gate_read::judge::scope_now(&read, &person, &item.place).is_some_and(|scope| core_gate_read::judge::subject_shown(&read.snapshot, &scope, subject))
    });
    if shown { Armer::Holds } else { Armer::Lapses }
}

#[cfg(test)]
pub(crate) fn armer_holds_for_test(gate: &Gate, item: &DueItem, job: &JobDecl, times: Times) -> bool {
    matches!(armer_now(gate, item, job, times), Armer::Holds)
}

/// Need COACH-JOB-SWITCH at the firing: the job's switch as it stands on the project chain of the place the firing is
/// judged at, the chain its call's Setting sources are read on, so a switch set off at a project stops the firings
/// there. `Ok(true)` for a job with no switch; `Err` when the switch does not read.
fn switch_on_at(gate: &Gate, view: &dyn View, job: &JobDecl, item: &DueItem) -> Result<bool, Refusal> {
    let Some(key) = &job.switch else { return Ok(true) };
    let place = item.location.place().copied().unwrap_or_else(crate::open::vault_place);
    let at = core_setting::ReadAt { chain: chain_of(view, place)?, ..core_setting::ReadAt::vault() };
    Ok(core_setting::value_in_force(view, &gate.tables.keys, key, &at)?.value == core_decls::setting::Value::Bool(true))
}

/// Need G22, before a held act of a firing goes on (a yes that came after the act was held): [`armer_now`] and
/// [`switch_on_at`] for the due row whose occurrence is the firing `work`, as they stand NOW. True when no due row is
/// that firing's (a firing of the job that hears, a row already closed).
pub(super) fn held_firing_may_go(gate: &Gate, work: core_run::WorkId, times: Times) -> bool {
    let view = gate.store.snapshot();
    let found = view.scan(&core_schedule::TABLE_DUE, b"").into_iter().find_map(|(_, stored)| {
        let row = core_schedule::DueRow::from_row(&stored)?;
        (core_run::work_of_occurrence(&row.key(), row.next_due()) == work).then(|| DueItem::of(row.key(), stored.place, &row, times.authority))
    });
    let Some(item) = found else { return true };
    let Some(job) = gate.tables.jobs.get(&item.key.job) else { return false };
    armer_now(gate, &item, job, times) == Armer::Holds && switch_on_at(gate, &view, job, &item).unwrap_or(false)
}

/// The parent chain of `place`'s project (Project's links), the place alone when it names none: the chain a Grant and
/// a Setting are judged on at a firing. `Err` when the chain does not read: the firing is refused, never judged on a
/// shorter chain that would skip a parent project's switch or Setting.
// NEED[c-jobs-3]: one pub helper in core-project for a place's chain, for this, `core_body::chain_at` and `judge::parent_chain_of`.
fn chain_of(view: &dyn View, place: core_rows::scope::Place) -> Result<core_scope::ParentChain, Refusal> {
    match place.project {
        core_rows::scope::Axis::One(project) => core_project::parent_chain(view, core_project::ProjectId(project)),
        core_rows::scope::Axis::Whole => Ok(core_scope::ParentChain::alone(place)),
    }
}

/// CHOICE[C35]: the armer lost the power: the Schedule's row is refused in its own commit, and no try is made. The
/// Grant's loss leaves no hold behind: a hold of the firing's act that an earlier tick left held (a stop between the
/// hold and the claim) is given back in that same commit. Where Line refuses the give-back, the row is refused all
/// the same and the report says why the hold stays.
fn refuse_row(gate: &mut Gate, pass: &mut Pass<'_>, item: &DueItem, act: Id) {
    let view = gate.store.snapshot();
    let left = give_back_left_held(gate, &view, act).unwrap_or_else(|r| {
        pass.refuse(r);
        Batch::new()
    });
    let refused = core_schedule::refuse(&view, &item.key, pass.now()).map(|batch| batch.and(left));
    drop(view);
    match refused.and_then(|batch| land(gate, firing(gate, item, b"refuse").batch(batch), pass.times)) {
        Ok(done) => pass.landed(done),
        Err(r) => pass.refuse(r),
    }
}

/// The give-back of a hold of `act` that is still held when its firing ends with no try. A hold whose act has an
/// intent stays held: a request of it was bound, and only its outcome says whether anything left (LN-5). So does
/// the hold of an act whose paid read may have been paid (need WEB-N2).
fn give_back_left_held(gate: &Gate, view: &dyn View, act: Id) -> Result<Batch, Refusal> {
    let hold = core_line::HeldFor::Act(act).hold_id();
    if core_line::read_hold(view, &hold).is_none_or(|h| h.state != core_line::HoldState::Held) {
        return Ok(Batch::new());
    }
    let call = crate::types::CallId(act);
    if !crate::effect::rows::intents_of_act(view, &call)?.is_empty() || crate::effect::may_have_paid(view, &call) {
        return Ok(Batch::new());
    }
    core_line::give_back(view, &crate::effect::this_machine(gate), &hold, core_line::NotHappened::RefusedBeforeSent)
}

/// The hold of a paid firing, and the take of it that THIS tick took (`None`: the hold was found, as an earlier try
/// left it, perhaps with an outcome not known, LN-5; the tick never gives such a hold back).
struct FiringHold {
    hold: core_line::HoldSummary,
    taken_now: Option<u32>,
}

/// For the closing commit of a firing whose act was refused and did not land: the give-back of the hold this tick
/// took for it. The door gives back the hold its own flight reached; a run refused before the door's hold step
/// leaves the tick's hold held, and nothing else would give it back. A hold that is no longer held needs nothing.
/// The give-back names the take the tick took, so it never gives back a later one. The hold of an act whose paid read
/// may have been paid stays held, as the door leaves it (need WEB-N2).
fn give_back_taken(gate: &Gate, view: &dyn View, act: Id, hold: Option<&FiringHold>) -> Result<Batch, Refusal> {
    let Some((hold, take)) = hold.and_then(|h| Some((h.hold.hold, h.taken_now?))) else { return Ok(Batch::new()) };
    if crate::effect::may_have_paid(view, &crate::types::CallId(act)) || core_line::read_hold(view, &hold).is_none_or(|h| h.state != core_line::HoldState::Held) {
        return Ok(Batch::new());
    }
    core_line::give_back_take(view, &crate::effect::this_machine(gate), &hold, take, core_line::NotHappened::RefusedBeforeSent)
}

/// The hold of a paid job's firing: the call door takes it for the firing's act, as for every paid act, on the line
/// the verb the job is run as pays from (for "the line of its place", Line's lookup) and in that verb's quote.
/// Refused when no line is found, when the line's payer must be asked, and when that verb holds nothing.
fn paid_hold(gate: &mut Gate, item: &DueItem, job: &JobDecl, act: Id, work: WorkId, times: Times) -> Result<FiringHold, Refusal> {
    let (req, origin) = firing_call(gate, item, job, act, work, times.recording)?;
    let taken_now = crate::call::hold_before(gate, req, origin, times)?;
    let row = core_line::read_hold_row(&gate.store.snapshot(), &core_line::HeldFor::Act(act).hold_id()).ok_or_else(|| {
        Refusal::new(core_run::words::HOLD_NOT_HELD, format!("the job {} is declared paid, and the verb it is run as holds nothing on a line", job.name))
    })?;
    Ok(FiringHold { hold: row.summary(), taken_now: taken_now.then_some(row.take) })
}

/// The pack that declares `job` (`core` for the core's own).
fn owner_of(gate: &Gate, job: &JobDecl) -> Name {
    gate.tables.jobs.declared(&job.name).map_or(core_pack::CORE, |d| d.owner.clone())
}

/// A pack's job as an act: its body is called by the job's name (`CompiledBody::call`).
/// Card T5: the firing is judged where its job is declared (`DueItem::location`), not at the
/// place the Store keeps the due row at. A call names a place, so the vault's own level is
/// the Gate's place of the vault's own rows. The verb the job is run as says where its place is
/// read from: the call, or the frame of its input, which then carries the same place (a frame
/// with no place is refused for such a verb before it is judged).
fn firing_call(
    gate: &Gate,
    item: &DueItem,
    job: &JobDecl,
    act: Id,
    work: WorkId,
    now: Moment,
) -> Result<(CallReq, Origin), Refusal> {
    let place = item.location.place().copied().unwrap_or_else(crate::open::vault_place);
    let owner = owner_of(gate, job);
    let args = declared_call_input(gate, item, job, &owner, &place, work, now)?;
    Ok(job_call(gate, job, owner, place, CallId(act), args, work))
}

/// Need G22: the input of a declarative job's call, built at the firing from the sources its declaration pins, in
/// order, each in the positional stored form. Refused, with nothing called, when the target is not in force here, when
/// the job declares a power that is not the target's own (the firing is judged under the target's declaration), when
/// the target can make money leave and the job is not declared paid, and when a source cannot be filled. A Setting is
/// read at the firing's place; nothing of it is kept in the due row.
fn declared_call_input(
    gate: &Gate,
    item: &DueItem,
    job: &JobDecl,
    owner: &Name,
    place: &core_rows::scope::Place,
    work: WorkId,
    now: Moment,
) -> Result<Vec<u8>, Refusal> {
    use core_decls::schedule::{ArgSource, JobAction};
    use core_decls::setting::Value;

    let Some(JobAction::Call { verb, args }) = &job.action else {
        // G81: a body's job runs with the key of the row it was armed for, or its cursor.
        return Ok(match &item.about {
            Some(about) => encode(about),
            None => item.cursor.clone().unwrap_or_default(),
        });
    };
    let refused = |why: String| {
        Refusal::new(
            core_schedule::words::CALL_NOT_DECLARED,
            format!("the job {} of {owner}: {why}", job.name),
        )
    };
    let target = gate.verbs.get(verb).ok_or_else(|| refused(format!("it calls {verb}, which is not in the table of verbs here")))?;
    if job.power.as_ref().is_some_and(|p| p != &target.entry.decl.power) {
        return Err(refused(format!("it declares the power {:?} and {verb} is judged under {}", job.power, target.entry.decl.power)));
    }
    if target.entry.decl.money.is_some() && !job.paid {
        return Err(refused(format!("{verb} can make money leave and the job is not declared paid")));
    }
    let view = gate.store.snapshot();
    let file_pin = |path: &str| {
        let row = core_pack::catalogue::read_row(&view, owner)?;
        core_pack::files::file_in_force(owner, row.as_ref(), path).map(|pin| pin.file.hash)
    };
    let setting = |key: &Name| {
        let at = core_setting::ReadAt {
            chain: chain_of(&view, *place)?,
            ..core_setting::ReadAt::vault()
        };
        core_setting::value_in_force(&view, &gate.tables.keys, key, &at).map(|v| v.value)
    };
    let mut input = Vec::new();
    for arg in args {
        let field = match arg {
            ArgSource::Literal(bytes) => bytes.clone(),
            ArgSource::Subject => encode(&item.key.subject.ok_or_else(|| refused("its call takes the arming's subject, and this arming names none".into()))?),
            ArgSource::Place => encode(place),
            ArgSource::FilePin(path) => encode(&file_pin(path)?),
            ArgSource::FilePinRow { table, path } => {
                encode(&RowKey::new(table.clone(), file_pin(path)?.0.to_vec()))
            }
            ArgSource::Setting(key) => match setting(key)? {
                Value::Bool(b) => encode(&b),
                Value::Int(i) => encode(&i),
                Value::Text(t) => encode(&t),
                Value::Name(n) => encode(&n),
                other => {
                    return Err(refused(format!(
                        "the key {key} holds {other:?}, which a call cannot take"
                    )));
                }
            },
            ArgSource::Agent(name) => encode(&firing_agent(gate, &view, owner, name)?.0),
            ArgSource::FiringRow => encode(&RowKey::by_id(core_run::TABLE_WORK, work.0)),
            ArgSource::FiringMomentPlusSetting(key) => {
                let ms = setting(key)?
                    .as_int()
                    .and_then(|n| u64::try_from(n).ok())
                    .ok_or_else(|| refused(format!("{key} must hold nonnegative milliseconds")))?;
                encode(&Moment(now.0.saturating_add(ms)))
            }
            ArgSource::SettingU32(key) => {
                let n = setting(key)?
                    .as_int()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| refused(format!("{key} must hold an Int in the u32 range")))?;
                encode(&n)
            }
        };
        input.extend_from_slice(&field);
    }
    Ok(input)
}

/// The same identity as Pack's tap, from the definition in force, never from a label or an old pin.
fn firing_agent(
    gate: &Gate,
    view: &dyn View,
    owner: &Name,
    name: &Name,
) -> Result<core_people::PersonId, Refusal> {
    let absent = || {
        Refusal::new(
            core_schedule::words::CALL_NOT_DECLARED,
            format!("the agent {name} is not admitted"),
        )
    };
    let (_, row) = core_pack::catalogue::read_row(view, owner)?
        .filter(|(_, row)| row.state == core_pack::PackState::Active)
        .ok_or_else(absent)?;
    let pin = row.pin_in_force().ok_or_else(absent)?;
    let decl = row.declaration(&pin.hash).map_err(|_| absent())?;
    let brought = decl.agents.iter().find(|a| &a.name == name).ok_or_else(absent)?;
    let seed: [&[u8]; 3] = [
        owner.as_str().as_bytes(),
        brought.name.as_str().as_bytes(),
        &brought.digest().0,
    ];
    let person = core_people::PersonId::of(&seed);
    // A person put out still has a standing: Out.
    gate.folded.people.is_in(&person).then_some(person).ok_or_else(absent)
}

/// One field in the positional stored form a verb's input is read in.
fn encode<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a plain value encodes")
}

/// The request of a job's firing, whoever names the act and its arguments (the due row's firing above, a stretch
/// of the job that hears): the verb of the job's name, called at `place`, which its frame carries too when the
/// verb reads its place from its input.
pub(super) fn job_call(gate: &Gate, job: &JobDecl, pack: Name, place: core_rows::scope::Place, call: CallId, args: Vec<u8>, work: WorkId) -> (CallReq, Origin) {
    let in_frame = gate.verbs.get(job.verb_called()).is_some_and(|row| row.entry.decl.place == core_pack_api::PlaceFrom::Input);
    let req = CallReq {
        call,
        verb: job.verb_called().clone(),
        input: core_pack_api::ActInput { place: in_frame.then_some(place), args, ..core_pack_api::ActInput::default() }.encode(),
        // TRIAL[gate-g7-tick-8]: a job presents no proof and `CallReq.presented` must hold one; built: `OneMachine`, which `call` must read under `Origin::Job` as "no person": the act runs under the pack's own Grant or the armer's.
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place,
    };
    (req, Origin::Job { pack, job: job.name.clone(), work: work.0 })
}

/// The firing as an act.
fn fire(gate: &mut Gate, pass: &mut Pass<'_>, item: &DueItem, job: &JobDecl, act: Id, work: WorkId) -> (Fired, Vec<core_run::Asked>) {
    let nothing_asked = |fired: Fired| (fired, Vec::new());
    let owner = owner_of(gate, job);
    if owner == core_pack::CORE {
        // TRIAL[gate-g7-tick-7]: a core job that is not a verb has no verb, no Grant and no judgement of its own: "judged again as it fires" is only the armer's Grant at Run's start (none for the core).
        let Some(core) = pass.core_jobs.iter().find(|c| c.job == job.name) else {
            let r = Refusal::new(words::NO_CORE_MOVE, format!("the core declares {} and has no move for it", job.name));
            pass.refuse(r.clone());
            return nothing_asked(Fired::Ended(EndHow::Failed { cause: r.word }));
        };
        // The move's commit carries the act's call key: found, the move landed before a crash
        // cut the try short, and the firing is done (Run's journal says "started"; the act's
        // commit says "applied": the two together tell it, which RN-4 leaves to a person).
        if crate::commit::find_call(&gate.store.snapshot(), &CallId(act)).is_some() {
            return nothing_asked(Fired::Ended(EndHow::Done));
        }
        let run = core.run;
        return nothing_asked(match run(gate, item, pass.times) {
            Ok(mv) if mv.is_empty() => Fired::Ended(EndHow::Done),
            Ok(mv) => {
                let mut c = firing(gate, item, b"move").batch(mv.batch);
                c.call = Some(CallId(act));
                c.acts = mv.acts;
                c.clear = mv.clear;
                match land(gate, c, pass.times) {
                    Ok(done) => {
                        pass.landed(done);
                        Fired::Ended(EndHow::Done)
                    }
                    Err(r) => {
                        let cause = r.word.clone();
                        pass.refuse(r);
                        Fired::Ended(EndHow::Failed { cause })
                    }
                }
            }
            Err(r) => {
                let cause = r.word.clone();
                pass.refuse(r);
                Fired::Ended(EndHow::Failed { cause })
            }
        });
    }
    // A pack's job: its body is called by the job's name, as an act. The job that hears is handed its stretch.
    let (answer, asked) = if job.hears() {
        match super::hear::fire(gate, pass, item, job, &owner, work) {
            Some(fired) => fired,
            None => return nothing_asked(Fired::Ended(EndHow::Done)),
        }
    } else {
        match firing_call(gate, item, job, act, work, pass.times.recording) {
            Ok((req, origin)) => crate::call::run_step(gate, req, origin, pass.times),
            Err(r) => {
                let cause = r.word.clone();
                pass.refuse(r);
                return nothing_asked(Fired::NotRun(cause));
            }
        }
    };
    let fired = match answer {
        CallAnswer::Done { receipt, .. } => {
            pass.receipt(receipt);
            Fired::Ended(EndHow::Done)
        }
        CallAnswer::Held { held, receipt } => {
            pass.receipt(receipt);
            // The held act's row by `call`'s own key (gate-g7-tick-9 checked: `held_key` is `by_id(gate.held, HeldId)`).
            Fired::Parked(WaitFor::Row(crate::call::held_key(&held)))
        }
        CallAnswer::Refused { refusal, receipt } => {
            // A refusal whose receipt is not a refusal's is of an act that stands (its bytes did not leave): what
            // it holds is its outcome's to settle, and the tick gives nothing back (LN-5).
            let stands = receipt.as_ref().is_some_and(|r| r.end != crate::types::ReceiptEnd::Refused);
            if let Some(receipt) = receipt {
                pass.receipt(receipt);
            }
            let cause = refusal.word.clone();
            pass.refuse(refusal);
            if stands { Fired::Ended(EndHow::Failed { cause }) } else { Fired::NotRun(cause) }
        }
    };
    (fired, asked_of(asked))
}

/// Only finishing advances the trigger; retry, refusal and wait stay Run's moves.
fn schedule_answer(
    view: &dyn View,
    key: &DueKey,
    now: Moment,
    answer: core_run::ScheduleAnswer,
    zones: &core_schedule::KnownZones,
) -> Result<Option<Batch>, Refusal> {
    match answer {
        core_run::ScheduleAnswer::Finish => {
            core_schedule::finish_with_zones(view, key, now, zones).map(Some)
        }
        other => core_run::schedule_answer_batch(view, key, now, other),
    }
}

/// Run's answer to the Schedule for every row whose start marker is written (schedule-4: a marker
/// is a failure only once Run says the try closed without a result; Run's rule settles
/// schedule-10: "the Schedule says when, the Run says whether"), by both tables
/// (`core_run::started_work`, `answer_for_started`). Part of the firing that started it, so it
/// takes nothing from the budget. A firing the tick ran to its end was answered in its close.
pub(super) fn answer_started(gate: &mut Gate, pass: &mut Pass<'_>) {
    let now = pass.now();
    for started in core_run::started_work(&gate.store.snapshot()) {
        let view = gate.store.snapshot();
        let answer = match core_run::answer_for_started(&view, &started) {
            Ok(answer) => answer,
            Err(r) => {
                pass.refuse(r);
                continue;
            }
        };
        let key = started.key;
        let batch = match schedule_answer(&view, &key, now, answer, &gate.known_zones) {
            Ok(Some(batch)) => batch,
            Ok(None) => continue,
            Err(r) => {
                pass.refuse(r);
                continue;
            }
        };
        let mut subject = key.bytes();
        subject.extend_from_slice(b"answer");
        let mut c = CoreCommit::new(gate, key.job.clone(), &subject).batch(batch);
        if let Some(stored) = view.get(&key.row_key()) {
            c.place = stored.place;
        }
        drop(view);
        match land(gate, c, pass.times) {
            Ok(done) => pass.landed(done),
            Err(r) => pass.refuse(r),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The core's own moves
// ---------------------------------------------------------------------------------------------

/// Check-in's three waits: the fired row's ask (`ask_of_due`), moved by `on_due` (the cutoff
/// first, then the window, then the rung, CHOICE C54). The fired row is started, so `on_due`
/// leaves it to the answer step, which finishes it. No ask waits on the row any more (it settled,
/// climbed, or a firing before a crash moved it already): nothing is left to do, and the firing
/// is done, so that a next try after a crash ends the occurrence instead of failing for ever.
pub(super) fn checkin_on_due(gate: &mut Gate, item: &DueItem, times: Times) -> Result<CoreMove, Refusal> {
    let view = gate.store.snapshot();
    let Some(ask) = core_checkin::ask_of_due(&view, &item.key) else { return Ok(CoreMove::default()) };
    let here = core_checkin::Here { machine: gate.machine, copy: gate.copy.storage, now: times.authority };
    core_checkin::on_due(&view, ask, &here).map(CoreMove::batch)
}

/// Replica's retry of an exchange: what this machine would send the peer now (`units_for`), sent
/// through the path port. No port, or a peer that cannot be reached, fails the try.
fn replica_retry_exchange(gate: &mut Gate, item: &DueItem, times: Times) -> Result<CoreMove, Refusal> {
    let peer = item
        .key
        .subject
        .map(MachineId)
        .ok_or_else(|| Refusal::new(words::MARKER_UNREADABLE, "an exchange's retry names no peer"))?;
    // The units leave the machine: the commits of plain reads that wait go to the disk first, or the try fails.
    gate.drain_waiting()?;
    let units = gate.units_for(peer, times);
    let from = MachineId(gate.machine);
    let path = gate
        .ports
        .path
        .as_mut()
        .ok_or_else(|| Refusal::new(core_replica::words::PEER_UNREACHABLE, "this machine has no path to other machines"))?;
    path.send(from, peer, units)?;
    Ok(CoreMove::default())
}

/// The key of the marker whose subject id is `subject`, among the markers of `work` (a due row's
/// subject is an id; the marker keeps the key the work names).
pub(super) fn marker_of(gate: &Gate, work: &Name, subject: Option<Id>) -> Option<Marker> {
    let subject = subject?;
    gate.store.markers(work).into_iter().find(|m| subject_of(&m.key) == subject)
}

/// The id a due row about a marker's key is armed under.
pub(super) fn subject_of(key: &[u8]) -> Id {
    Id::of(PURPOSE_TICK, &[b"subject", key])
}

/// Arms a one-time due row of `job` about `subject` at `at`, unless one is armed already; `None`
/// when there is nothing to write.
pub(super) fn arm_once(gate: &Gate, pass: &Pass<'_>, job: &Name, subject: Id, at: Moment) -> Result<Option<Batch>, Refusal> {
    let view = gate.store.snapshot();
    if view.get(&DueKey::new(job.clone(), Some(subject)).row_key()).is_some() {
        return Ok(None);
    }
    let jobs = jobs_here(gate, pass.core_jobs);
    let decl = jobs.get(job).ok_or_else(|| Refusal::new(words::NO_CORE_MOVE, format!("no job {job} is declared here")))?;
    let arming = core_schedule::Arming {
        now: pass.times.recording,
        place: crate::open::vault_place(),
        this_copy: gate.copy.storage,
        armed_by: None,
    };
    let trigger = core_decls::schedule::Trigger::At(at);
    core_schedule::arm_with_zones(
        &view,
        decl,
        Some(subject),
        Some(trigger),
        &InForce::new(),
        &arming,
        &gate.known_zones,
    )
    .map(Some)
}

/// A due row's key as the row it is about: the marker key read back (`RowKey` in postcard).
pub(super) fn row_key_of(marker: &Marker) -> Result<RowKey, Refusal> {
    postcard::from_bytes::<RowKey>(&marker.key).map_err(|_| Refusal::new(words::MARKER_UNREADABLE, "the marker names no row"))
}
