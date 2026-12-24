// PORTED FROM crates/oneiron/src/schedule/arm/due_times.rs @ fc850abbb26
//! What is due at a moment handed in, and the rule after downtime or a restore. All pure: the
//! Schedule answers and writes nothing here (SC-6).

use crate::civil::KnownZones;
use crate::row::{ArmedBy, DueKey, DueRow, Retry, ThisCopy, parse_index_key};
use crate::trigger::Trigger;
use crate::{TABLE_DUE, TABLE_DUE_INDEX};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Location, Moment, Place};
use core_rows::store::{RowKey, View};
use std::collections::BTreeSet;

/// What `tick` does with a due row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Claim it as a Run and pass it through `call`; write [`start`](crate::start) first.
    Start,
    /// Later than its job allows: [`lapse`](crate::lapse); it never runs (SC-3).
    Lapse,
}

/// One due row, as `tick` needs it. It carries everything the firing needs, so the Gate reads no
/// Setting and no declaration to fire it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueItem {
    pub key: DueKey,
    /// Where the firing is judged (card T5): the vault's own level, or the place of the job's subject.
    pub location: Location,
    /// The place the Store keeps the row at: Run and the Gate's tick keep the run's rows and the firing's own
    /// commits there. The firing is judged at `location`.
    pub place: Place,
    /// The power the run needs from its pack's own Grant; `None`: a job of the core (card T17).
    pub power: Option<Name>,
    /// A run can make money leave: the Gate holds the amount on a Line before the run (card T17).
    pub paid: bool,
    /// The occurrence it serves.
    pub occurrence: Moment,
    /// When it became due: its occurrence, a resumed run's time, or a run asked for now.
    pub due_at: Moment,
    pub trigger: Trigger,
    /// Whose power the Gate looks up again as it fires (SC-7); `None`: the core armed it.
    pub armed_by: Option<ArmedBy>,
    /// Where a run that stopped at its budget goes on from.
    pub cursor: Option<Vec<u8>>,
    pub requested: bool,
    pub retry: Option<Retry>,
    pub failures: u32,
    pub verdict: Verdict,
    /// The row a body of the job's pack armed it for (need G81); `None`: armed by the core, or about no row.
    pub about: Option<RowKey>,
    /// For a job declared `runs_armers_program`: the program row pinned at arming time.
    pub program: Option<RowKey>,
}

impl DueItem {
    /// The item of the due row `row` at `key`, kept at `place`, as [`due`] lists it at `now` (the Gate asks it again of
    /// a firing's row before a held act of that firing goes on).
    pub fn of(key: DueKey, place: Place, row: &DueRow, now: Moment) -> DueItem {
        DueItem {
            key,
            location: row.location,
            place,
            power: row.power.clone(),
            paid: row.paid,
            occurrence: row.next_due,
            due_at: row.due_at(),
            trigger: row.trigger.clone(),
            armed_by: row.armed_by,
            cursor: row.cursor.clone(),
            requested: row.requested_at.is_some(),
            retry: row.retry.clone(),
            failures: row.failures,
            verdict: if row.past_its_window(now) { Verdict::Lapse } else { Verdict::Start },
            about: row.about.clone(),
            program: row.program.clone(),
        }
    }

    /// The key under which `tick` enqueues this firing as a Run: the row and its occurrence, so the
    /// same occurrence enqueued twice is one piece of work (step 3 1.14, "enqueue").
    /// TRIAL[schedule-10]: a retry by back-off keeps the occurrence, so it is the same work; whether it is Run's next try is Run's.
    pub fn work_key(&self) -> Vec<u8> {
        let mut out = self.key.bytes();
        out.extend_from_slice(&self.occurrence.0.to_be_bytes());
        out
    }
}

/// What is due at `now`, in due order (SC-3: "in due order"): a range of the due index from its
/// start up to `now` (its key begins with the due time, so key order is due order). A row whose run is in flight is not
/// due; on a copy that has not joined, a row that came with the image is not due (SC-5).
pub fn due(view: &dyn View, now: Moment, copy: &ThisCopy) -> Vec<DueItem> {
    let mut out = Vec::new();
    let after_now = now.0.checked_add(1).map(u64::to_be_bytes);
    for (index_key, _) in view.scan_range(&TABLE_DUE_INDEX, &[], after_now.as_ref().map(|b| &b[..]), usize::MAX) {
        let Some((at, key)) = parse_index_key(&index_key) else { continue };
        let Some(stored) = view.get(&key.row_key()) else { continue };
        let Some(row) = DueRow::from_row(&stored) else { continue };
        // An entry that is not the row's own time is stale; `index_faults` names it.
        if row.due_at() != at || row.started_at.is_some() || !row.may_start_on(copy) {
            continue;
        }
        out.push(DueItem::of(key, stored.place, &row, now));
    }
    out
}

/// The rows whose start marker is written, with the moment of the start. `tick` asks Run about
/// each: a try that closed without a result is a [`fail`](crate::fail) (TRIAL[schedule-4]).
pub fn started(view: &dyn View) -> Vec<(DueKey, Moment)> {
    view.scan(&TABLE_DUE, &[])
        .into_iter()
        .filter_map(|(bytes, stored)| {
            let row = DueRow::from_row(&stored)?;
            Some((DueKey::parse(&bytes)?, row.started_at?))
        })
        .collect()
}

/// When a stopped vault must be started again: the earliest due time among rows whose job wakes a
/// stopped vault and that may start on this copy (the host's idle call, N104; ARCH-0086
/// `next_due_at`). `None`: nothing needs it.
pub fn next_wake(view: &dyn View, copy: &ThisCopy) -> Option<Moment> {
    view.scan(&TABLE_DUE_INDEX, &[]).into_iter().find_map(|(index_key, _)| {
        let (at, key) = parse_index_key(&index_key)?;
        let row = DueRow::from_row(&view.get(&key.row_key())?)?;
        (row.wakes_stopped_vault && row.started_at.is_none() && row.may_start_on(copy) && row.due_at() == at)
            .then_some(at)
    })
}

/// SC-1 as a check over a view: every due row has exactly one index entry, at its due time, and
/// every index entry names a row due at that time. Empty when it holds.
pub fn index_faults(view: &dyn View) -> Vec<String> {
    let mut faults = Vec::new();
    let present: BTreeSet<Vec<u8>> = view.scan(&TABLE_DUE_INDEX, &[]).into_iter().map(|(k, _)| k).collect();
    let mut wanted = BTreeSet::new();
    for (bytes, stored) in view.scan(&TABLE_DUE, &[]) {
        match (DueKey::parse(&bytes), DueRow::from_row(&stored)) {
            (Some(key), Some(row)) => {
                let entry = key.index_key(row.due_at()).key;
                if !present.contains(&entry) {
                    faults.push(format!("the due row of {} has no index entry at {:?}", key.job, row.due_at()));
                }
                wanted.insert(entry);
            }
            _ => faults.push("a due row could not be read".to_string()),
        }
    }
    for stale in present.difference(&wanted) {
        faults.push(format!("the index entry {:?} names no row due at that time", parse_index_key(stale)));
    }
    faults
}

/// How the vault was away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Away {
    /// It was stopped, or the machine was off, for this long.
    Down { for_ms: u64 },
    /// An owner's restore landed (SC-4).
    Restored,
}

/// What happens to one due row after the vault was away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterAbsence {
    /// Its time has not come.
    NotDue { due_at: Moment },
    /// A repeating job that is late: it runs once, then counts on from now (SC-2). `missed` is how
    /// many occurrences came due; it runs once whatever the number.
    RunsOnceThenCountsOn { missed: u64, next_after_run: Moment },
    /// After a restore a repeating job does not run for what it missed: it is next due after now (SC-4).
    CountsOnFromNow { next_due: Moment },
    /// A one-time deadline in the past still stands and fires, late (SC-3).
    FiresLate { late_by_ms: u64 },
    /// Later than its own declared window: the occurrence is dropped and never runs (SC-3).
    Lapses { late_by_ms: u64 },
    /// It came with a restored image and this copy has not joined a live machine (SC-5).
    WaitsForJoin,
}

/// The two rules of DESIGN.md 3.14 ("After downtime or a restore") and the rule for a copy that
/// has not joined, as one pure function. How long the vault was down changes nothing: a repeating
/// job runs once however many occurrences it missed, and a window is measured from the due time.
/// `zones`: the zone rules known here; a wall time whose zone is not among them is refused, as `rebase` refuses it.
pub fn after_absence(row: &DueRow, now: Moment, away: Away, copy: &ThisCopy, zones: &KnownZones) -> Result<AfterAbsence, Refusal> {
    if !row.may_start_on(copy) {
        return Ok(AfterAbsence::WaitsForJoin);
    }
    if away == Away::Restored
        && let Some(rebased) = row.rebased(now, zones)?.or_else(|| (!row.trigger.is_once()).then(|| row.clone()))
    {
        return Ok(AfterAbsence::CountsOnFromNow { next_due: rebased.next_due });
    }
    let due_at = row.due_at();
    if due_at > now {
        return Ok(AfterAbsence::NotDue { due_at });
    }
    let late_by_ms = now.0 - due_at.0;
    if row.past_its_window(now) {
        return Ok(AfterAbsence::Lapses { late_by_ms });
    }
    Ok(match row.trigger.period_ms() {
        None => AfterAbsence::FiresLate { late_by_ms },
        Some(period) => {
            // A run asked for now, or a resumed one, may come before the occurrence: then none was missed.
            let missed = if row.next_due > now { 0 } else { (now.0 - row.next_due.0) / period.max(1) + 1 };
            let next_after_run = row.next_occurrence(now, zones)?.unwrap_or(row.next_due);
            AfterAbsence::RunsOnceThenCountsOn { missed, next_after_run }
        }
    })
}
