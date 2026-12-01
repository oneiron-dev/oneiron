//! Claiming what is due: the join with the Schedule that its `NOTES.md` asks for (step 2, 4.4
//! `tick`: Replica, then Schedule and the markers, then Run claims for this machine, then `call`).
//!
//! The rule for two retry mechanisms (schedule-10), settled here: **the Schedule says when, the
//! Run says whether.** A firing's failure is retried only by the Schedule's back-off (SC-9), and
//! only when Run would let the core make the next try (RN-5: the job may be taken again). The
//! firing after the back-off serves the same occurrence, so it is the same piece of work, and its
//! claim is that work's next try, naming the try it goes on from. Run makes no next try of
//! scheduled work at any other time; when it would not let the core try again, the occurrence is
//! over (`Finish`) and a person asks again.

use crate::executor::{Home, machine_in};
use crate::record::journal_says_started;
use crate::rows::{
    Executor, Holder, NewWork, StartedUnder, TriedAgain, TryRow, TryStatus, WorkKind, WorkOutcome, WorkRow, in_form,
    journal_key, load_work, open_draft, read_try, read_work, state_of, try_draft, try_key, work_draft,
};
use crate::tries::{claim_in_memory, first_try, new_try, start_in_memory};
use crate::{
    ClosedAs, EXECUTOR_LIFE, EndHow, ExecutorMove, ExecutorState, Here, KIND_JOURNAL, TRY_LIFE, TryId, TryMove, TryState,
    WorkId, this_copy, words,
};
use core_base::fingerprint::Id;
use core_line::HoldSummary;
use core_machine::{MachineId, MachinePart};
use core_base::register::{Refusal, Register};
use core_rows::replica::CopyState;
use core_decls::schedule::{JobDecl, RunsOn};
use core_schedule::{DueItem, DueKey, DueRow, Verdict};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Expected, View};
use std::collections::BTreeSet;

/// The piece of work of one occurrence of a due row: the Schedule's work key, so the same
/// occurrence fired twice is one piece of work (step 3 1.14, "enqueue").
pub fn work_of_due(item: &DueItem) -> WorkId {
    crate::occurrence::work_of_occurrence(&item.key, item.occurrence)
}

/// May this machine claim the due item? The reads ([`came_with_image`]), then the judgement on
/// values ([`may_claim`]). `home` is the Gate's one answer to "is this machine the home in force"
/// (card T13), the value [`deliver_outcome`](crate::deliver_outcome) takes too.
pub fn may_claim_here(
    view: &dyn View,
    item: &DueItem,
    job: &JobDecl,
    here: MachineId,
    copy: CopyState,
    machines: &MachinePart,
    home: Home,
) -> Result<(), Refusal> {
    may_claim(item, job, here, machines, home, !copy.joined && came_with_image(view, item, copy))
}

/// True when the due row, or the latest try of its work, was made on another copy than this one:
/// it came with an image. The two rows a claim on a copy that has not joined is judged by.
pub fn came_with_image(view: &dyn View, item: &DueItem, copy: CopyState) -> bool {
    let schedule_copy = this_copy(copy);
    let row_came_with_image =
        view.get(&item.key.row_key()).and_then(|r| DueRow::from_row(&r)).is_none_or(|row| row.came_with_image(&schedule_copy));
    let try_came_with_image = read_work(view, work_of_due(item))
        .and_then(|work| work.latest().map(|s| s.id))
        .and_then(|latest| read_try(view, latest))
        .is_some_and(|tr| tr.made_on != copy.storage);
    row_came_with_image || try_came_with_image
}

/// The judgement, on values. Not past its window (that is a lapse); only on a machine that is in;
/// a job wanted once in the vault only on the home machine in force (CHOICE C12; card T13: Run
/// reads no home of its own, the Gate hands its one answer in, so with no home in force no
/// machine claims and the job waits); on a copy that has not joined, nothing that came with the
/// image: neither the due row nor a try of its work (`waits_for_join`; RP-12, SC-5).
pub fn may_claim(
    item: &DueItem,
    job: &JobDecl,
    here: MachineId,
    machines: &MachinePart,
    home: Home,
    waits_for_join: bool,
) -> Result<(), Refusal> {
    if item.verdict != Verdict::Start {
        return Err(Refusal::new(core_schedule::words::PAST_ITS_WINDOW, "the occurrence lapses; it is not claimed"));
    }
    if !machine_in(machines, here) {
        return Err(Refusal::new(words::NOT_NAMED, "this machine is not in the vault"));
    }
    if job.runs_on == RunsOn::HomeMachine && home != Home::ThisMachine {
        return Err(Refusal::new(words::HOME_MACHINE_ONLY, format!("{} runs only on the home machine", job.name)));
    }
    if waits_for_join {
        return Err(Refusal::new(words::WAITS_FOR_JOIN, "it came with the image and this copy has not joined (RP-12)"));
    }
    Ok(())
}

/// The due items this machine may claim, in the Schedule's due order. An item whose job is not in
/// the table handed in is left out.
pub fn claimable_here<'a>(
    view: &dyn View,
    items: &'a [DueItem],
    jobs: &Register<JobDecl>,
    here: MachineId,
    copy: CopyState,
    machines: &MachinePart,
    home: Home,
) -> Vec<&'a DueItem> {
    items
        .iter()
        .filter(|item| {
            jobs.get(&item.key.job).is_some_and(|job| may_claim_here(view, item, job, here, copy, machines, home).is_ok())
        })
        .collect()
}

/// What the Gate hands a claim of a due item.
#[derive(Clone, Copy, Debug)]
pub struct DueStart<'a> {
    /// The act of this firing, which `call` judges again (SC-7).
    pub act: Id,
    pub holder: Holder,
    pub lease_ms: u64,
    pub hold: Option<&'a HoldSummary>,
    /// Whether this machine is the home in force, as the Gate's tick answers it (card T13).
    pub home: Home,
}

/// A claimed firing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueClaim {
    pub work: WorkId,
    pub try_id: TryId,
    /// One batch: the Schedule's start marker first, then the Run's rows, in that order.
    pub batch: Batch,
}

/// Claims a due item for this machine. One batch, in the order the Schedule's notes state: its
/// start marker (written before the work, SC-6) and then Run's claim, which lands with it; the
/// try is then started through `call`, where the armer's power is looked up again, and its
/// "started" is a commit of its own before the effect. A new occurrence makes the work and try 1;
/// a firing again after a back-off makes the next try of the same work (schedule-10).
pub fn claim_due(
    view: &dyn View,
    here: &Here,
    item: &DueItem,
    job: &JobDecl,
    machines: &MachinePart,
    start: DueStart<'_>,
) -> Result<DueClaim, Refusal> {
    // The Gate judged the armer's Grant when it admitted the firing, and `call` looks it up again at the start (SC-7).
    let rows = claimed_due(view, here, item, job, machines, &start, true)?;
    let batch = rows.steps.put(try_draft(rows.place, &rows.tr)?).put(work_draft(rows.place, &rows.row)?);
    Ok(DueClaim { work: rows.work, try_id: rows.tr.id, batch })
}

/// Claims a due item AND starts its try in ONE batch: the Schedule's start marker first, then
/// Run's work, try, claim and "started" (journal entry 0, expected absent). The firing's act comes
/// after this commit, so "started" is still committed before the work exists (RN-1, RN-9). A
/// commit fewer than [`claim_due`] then `start`; a crash can no longer fall between the claim and
/// the start (gate-g7-tick's first crash case). `grant_live` is the Gate's look-up of the armer's
/// Grant (SC-7, RN-10): a Grant that is gone refuses the claim with `run.grant_gone`, and the Gate
/// answers the due row with `core_schedule::refuse` (the row "due, the armer no longer holds the
/// power | refuse", CHOICE C35) instead of a try closed as revoked.
// CHOICE[T19]: Schedule's start marker, Run's claim and Run's "started" in one commit; step 3 1.12 says the marker is "a transaction of its own, before the work".
pub fn claim_due_and_start(
    view: &dyn View,
    here: &Here,
    item: &DueItem,
    job: &JobDecl,
    machines: &MachinePart,
    start: DueStart<'_>,
    grant_live: bool,
) -> Result<DueClaim, Refusal> {
    let mut rows = claimed_due(view, here, item, job, machines, &start, grant_live)?;
    let entry = start_in_memory(&mut rows.row, &mut rows.tr, rows.executor, here, &start.holder, start.hold)?;
    let journal = journal_key(rows.tr.id, 0);
    let batch = rows
        .steps
        .expect(journal.clone(), Expected::Absent)
        .put(in_form(journal, KIND_JOURNAL, rows.place, &entry)?)
        .put(try_draft(rows.place, &rows.tr)?)
        .put(work_draft(rows.place, &rows.row)?);
    Ok(DueClaim { work: rows.work, try_id: rows.tr.id, batch })
}

/// A due item's claim in memory: the Schedule's start marker and Run's expectations in `steps`,
/// the work row and the claimed try still to be put.
struct ClaimedDue {
    work: WorkId,
    row: WorkRow,
    tr: TryRow,
    executor: Executor,
    place: Place,
    steps: Batch,
}

fn claimed_due(
    view: &dyn View,
    here: &Here,
    item: &DueItem,
    job: &JobDecl,
    machines: &MachinePart,
    start: &DueStart<'_>,
    grant_stands: bool,
) -> Result<ClaimedDue, Refusal> {
    may_claim_here(view, item, job, here.machine, here.copy, machines, start.home)?;
    let schedule = core_schedule::start(view, &item.key, here.now, &this_copy(here.copy))?;
    let work = work_of_due(item);
    // Where the Store keeps the run's rows. The firing is judged at `item.location`, by the Gate.
    let place = item.place;
    match read_work(view, work) {
        None => {
            // CHOICE[C12]: every firing claims a Run; a job wanted once in the vault is named only for the home machine.
            let new = NewWork {
                work,
                kind: WorkKind {
                    name: job.name.clone(),
                    may_be_taken_again: job.may_be_taken_again,
                    tried_again: TriedAgain::ByTheSchedule,
                },
                place,
                // CHOICE[T17]: money may leave for a job when its declaration says so; no host says it by hand.
                paid: job.paid,
                named: BTreeSet::from([here.machine]),
                root: None,
                started_under: StartedUnder { act: start.act, grant: item.armed_by.and_then(|a| a.grant) },
                parent: None,
            };
            let (mut row, mut tr, batch) = first_try(view, here, new, start.lease_ms)?;
            let executor =
                claim_in_memory(&mut row, None, &mut tr, here, start.holder, start.lease_ms, grant_stands, start.hold)?;
            let steps = schedule.and(batch.expect(try_key(tr.id), Expected::Absent).put(open_draft(place, tr.id)?));
            Ok(ClaimedDue { work, row, tr, executor, place, steps })
        }
        Some(_) => {
            let again = fired_again(view, here, work, start, grant_stands)?;
            Ok(ClaimedDue { steps: schedule.and(again.steps), ..again })
        }
    }
}

/// The firing of an occurrence whose work exists: the Schedule backed off after a failure and
/// fires it again. The executor here renews its lease, or takes the work again when it ran out
/// between firings, then makes and claims the next try.
fn fired_again(
    view: &dyn View,
    here: &Here,
    work: WorkId,
    start: &DueStart<'_>,
    grant_stands: bool,
) -> Result<ClaimedDue, Refusal> {
    let stored = load_work(view, work)?;
    let mut row = stored.value.clone();
    if row.open_try.is_some() {
        return Err(Refusal::new(words::IN_FLIGHT, "a try of this occurrence is not closed"));
    }
    match row.outcome() {
        Some(WorkOutcome::Cancelled) => return Err(Refusal::new(words::CANCELLED, "the work was cancelled (RN-14)")),
        Some(outcome) => return Err(Refusal::new(words::HAS_OUTCOME, format!("the occurrence is over: {outcome:?}"))),
        None => {}
    }
    let latest = row.latest().cloned().ok_or_else(|| Refusal::new(words::NO_SUCH_TRY, "the work has no try"))?;
    // A try that never started did nothing, so firing again is not taking the work again; the
    // Schedule's back-off (SC-9: "also a start that was cut short") brought it here.
    // CHOICE[T7]: RN-5 is read as asking for a person only after a try that started; a firing again after a claim with no "started" entry needs none.
    if !row.kind().may_be_taken_again && !never_started(view, &latest) {
        return Err(Refusal::new(words::NEEDS_A_PERSON, "this job is not taken again without a person (RN-5)"));
    }
    let Some(old) = row.executor().filter(|e| e.machine == here.machine) else {
        return Err(Refusal::new(words::NOT_THE_EXECUTOR, "only the executor's machine makes tries of the work"));
    };
    let executor = renewed_or_taken_again(old, here, start.lease_ms)?;
    row.executor = Some(executor);
    TRY_LIFE.go(latest.state, TryMove::NextTry, TryState::Ready)?;
    let mut tr = new_try(&mut row, executor, here, Some(latest.id));
    // The act is this firing's; the Grant stays the one the work started under (RN-10).
    tr.record.act = start.act;
    let executor = claim_in_memory(&mut row, None, &mut tr, here, start.holder, start.lease_ms, grant_stands, start.hold)?;
    let place = stored.place();
    let steps =
        stored.expect_unchanged(Batch::new()).expect(try_key(tr.id), Expected::Absent).put(open_draft(place, tr.id)?);
    Ok(ClaimedDue { work, row, tr, executor, place, steps })
}

/// The executor's own machine goes on with work it holds no open try of: its lease renewed while it runs, else the
/// work taken again under the next fence number (the first table's "renew" and "take again").
pub(crate) fn renewed_or_taken_again(old: Executor, here: &Here, lease_ms: u64) -> Result<Executor, Refusal> {
    let lease_end = Moment(here.now.0.saturating_add(lease_ms));
    Ok(match state_of(Some(old), here.now) {
        ExecutorState::Held => {
            EXECUTOR_LIFE.go(ExecutorState::Held, ExecutorMove::Renew, ExecutorState::Held)?;
            Executor { lease_end: old.lease_end.max(lease_end), ..old }
        }
        state => {
            EXECUTOR_LIFE.go(state, ExecutorMove::TakeAgain, ExecutorState::Held)?;
            Executor { fence: old.fence + 1, lease_end, ..old }
        }
    })
}

/// True when the try a status names was closed before it started: lapsed or given back, with no
/// "started" in this machine's journal (RN-1: "started" is written before the work exists).
pub(crate) fn never_started(view: &dyn View, status: &TryStatus) -> bool {
    status.state == TryState::Closed
        && matches!(status.closed_as, Some(ClosedAs::Lapsed | ClosedAs::GivenBack))
        && read_try(view, status.id).is_some_and(|tr| !tr.started())
        && !journal_says_started(view, status.id)
}

/// What the Run answers the Schedule about the work of an occurrence it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleAnswer {
    /// A try is not closed, or is unconfirmed (RN-4): the due row stays started.
    Wait,
    /// The occurrence is over: done, cancelled, written off, or failed in a way the core does not
    /// try again (a person asks again). A repeating job counts on (SC-2).
    Finish,
    /// Failed or lapsed, and the core may make the next try: the Schedule backs off (SC-9) and
    /// fires the same occurrence again.
    Fail,
    /// The Grant the firing ran under was taken back (SC-7; CHOICE C35).
    Refuse,
}

/// The answer to the Schedule when a try of an occurrence's work ends (schedule-4: `tick` asks
/// Run about each started due row).
pub fn answer_for_schedule(view: &dyn View, work: WorkId) -> Result<ScheduleAnswer, Refusal> {
    let row = read_work(view, work).ok_or_else(|| Refusal::new(words::NO_SUCH_WORK, format!("no work {work}")))?;
    if row.open_try().is_some() {
        return Ok(ScheduleAnswer::Wait);
    }
    if row.outcome().is_some() {
        return Ok(ScheduleAnswer::Finish);
    }
    let retried = row.kind().may_be_taken_again;
    Ok(match row.latest().and_then(|s| s.closed_as.as_ref()) {
        Some(ClosedAs::Revoked) => ScheduleAnswer::Refuse,
        Some(ClosedAs::Ended(EndHow::Failed { .. }) | ClosedAs::Lapsed) if retried => ScheduleAnswer::Fail,
        _ => ScheduleAnswer::Finish,
    })
}

/// The Schedule's move for an answer, as a batch for the Gate; `None` for [`ScheduleAnswer::Wait`].
pub fn schedule_answer_batch(
    view: &dyn View,
    key: &DueKey,
    now: Moment,
    answer: ScheduleAnswer,
) -> Result<Option<Batch>, Refusal> {
    Ok(match answer {
        ScheduleAnswer::Wait => None,
        ScheduleAnswer::Finish => Some(core_schedule::finish(view, key, now)?),
        ScheduleAnswer::Fail => Some(core_schedule::fail(view, key, now)?),
        ScheduleAnswer::Refuse => Some(core_schedule::refuse(view, key, now)?),
    })
}
