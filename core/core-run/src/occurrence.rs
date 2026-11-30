//! The work of one occurrence of a due row, read without rebuilding Run's rule outside Run
//! (gate-g7-tick-10: "`started()` gives no occurrence, so I rebuild Run's work id myself"), and
//! the answer to the Schedule for a started row, with the close of a try in the same batch.

use crate::due::{ScheduleAnswer, never_started, schedule_answer_batch};
use crate::rows::{ClosedAs, EndHow, Holder, TryRef, WorkRow, read_work};
use crate::signed::{EndVerdict, signed_here};
use crate::tries::ended;
use core_machine::MachinePart;
use crate::{Here, WorkId, words};
use core_base::register::Refusal;
use core_schedule::{DueKey, DueRow};
use core_rows::scope::Moment;
use core_rows::store::{Batch, View};

/// Run's rule for the piece of work of one occurrence of a due row: the row's key and the
/// occurrence it serves, so the same occurrence fired twice is one piece of work (step 3 1.14,
/// "enqueue"; schedule-10). [`work_of_due`](crate::work_of_due) is this rule for a `DueItem`.
// TRIAL[run-16]: the name `work_of_due` is taken by the first pass with a `DueItem`; the rule on a key and an occurrence is `work_of_occurrence`.
pub fn work_of_occurrence(key: &DueKey, occurrence: Moment) -> WorkId {
    let mut work_key = key.bytes();
    work_key.extend_from_slice(&occurrence.0.to_be_bytes());
    WorkId::of(&[b"schedule.due", &work_key])
}

/// A due row whose start marker is written, with the occurrence it serves and its work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartedOccurrence {
    pub key: DueKey,
    /// When its start marker was written.
    pub started_at: Moment,
    /// The occurrence the firing serves: the row's `next_due`, which a start, a failure and a
    /// back-off keep.
    pub occurrence: Moment,
    pub work: WorkId,
}

/// The started occurrence of one due row, or `None` when it is not started (or not here).
pub fn started_occurrence(view: &dyn View, key: &DueKey) -> Option<StartedOccurrence> {
    let row = DueRow::from_row(&view.get(&key.row_key())?)?;
    let started_at = row.started_at()?;
    // TRIAL[run-16]: a row armed again while started keeps its marker and moves `next_due` (schedule-5); its work is then not found. The Schedule's marker should keep the occurrence it started.
    let occurrence = row.next_due();
    Some(StartedOccurrence { key: key.clone(), started_at, occurrence, work: work_of_occurrence(key, occurrence) })
}

/// Every due row whose start marker is written, with its work, in the Schedule's key order: what
/// `tick` asks Run about (schedule-4). Replaces `core_schedule::started` plus a work id rebuilt by
/// hand.
pub fn started_work(view: &dyn View) -> Vec<StartedOccurrence> {
    core_schedule::started(view).into_iter().filter_map(|(key, _)| started_occurrence(view, &key)).collect()
}

/// The answer to the Schedule for a started occurrence, by both tables: as
/// [`answer_for_schedule`](crate::answer_for_schedule), but a try that was closed before it
/// started (a claim that lapsed or was given back, with no "started" in the journal) is a
/// failure the Schedule backs off from, of any kind of job (step 3 1.12, the row "fail; or the
/// start marker is found at the next pass"; SC-9: "also a start that was cut short"), and its
/// next firing is the same work's next try (`claim_due` allows it: nothing ran).
pub fn answer_for_started(view: &dyn View, started: &StartedOccurrence) -> Result<ScheduleAnswer, Refusal> {
    let row = read_work(view, started.work).ok_or_else(|| Refusal::new(words::NO_SUCH_WORK, format!("no work {}", started.work)))?;
    let cut_short = row.latest().is_some_and(|latest| never_started(view, latest));
    Ok(answer_of(&row, cut_short))
}

/// The answer from the work's row as it stands (or as a move leaves it in memory).
pub(crate) fn answer_of(row: &WorkRow, cut_short: bool) -> ScheduleAnswer {
    if row.open_try().is_some() {
        return ScheduleAnswer::Wait;
    }
    if row.outcome().is_some() {
        return ScheduleAnswer::Finish;
    }
    if cut_short {
        return ScheduleAnswer::Fail;
    }
    let retried = row.kind().may_be_taken_again;
    match row.latest().and_then(|s| s.closed_as.as_ref()) {
        Some(ClosedAs::Revoked) => ScheduleAnswer::Refuse,
        Some(ClosedAs::Ended(EndHow::Failed { .. }) | ClosedAs::Lapsed) if retried => ScheduleAnswer::Fail,
        _ => ScheduleAnswer::Finish,
    }
}

/// The end of a firing's try AND the Schedule's answer, in ONE batch: Run's end (the try closed,
/// the work's outcome), then the Schedule's `finish`, `fail` or `refuse` on the due row `key`, from
/// the work's row as the end leaves it. Run's rows and the due row are different rows, so the two
/// moves' expectations do not meet. A commit fewer than `end` then the answer step; nothing can
/// fall between them (gate-g7-tick's trial point 4, "after the end, before the answer"). With
/// `signed`, the end is checked against the Gate's verdict of this machine's signature and carries
/// it, as [`end_signed`](crate::end_signed) does (RN-6).
// TRIAL[run-12]: the close of a try and the Schedule's next due time in one commit; step 3's tables have them as two moves of two notions, and neither asks for two commits.
pub fn close_and_answer(
    view: &dyn View,
    here: &Here,
    at: TryRef,
    holder: &Holder,
    how: EndHow,
    key: &DueKey,
    signed: Option<(&EndVerdict, &MachinePart)>,
) -> Result<(ScheduleAnswer, Batch), Refusal> {
    let closing = ended(view, here, at, holder, how)?;
    let answer = answer_of(&closing.work, false);
    let schedule = schedule_answer_batch(view, key, here.now, answer)?;
    let batch = match signed {
        Some((verdict, machines)) => signed_here(closing, here, verdict, machines)?,
        None => closing.batch(),
    };
    Ok((answer, match schedule {
        Some(schedule) => batch.and(schedule),
        None => batch,
    }))
}
