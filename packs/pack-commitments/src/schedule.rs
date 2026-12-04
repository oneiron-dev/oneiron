//! The schedule's evaluator (port of `commitment_schedule.rs`, `commitment_schedule/payload.rs` and
//! `commitment_schedule/projection/occurrences.rs`): which window and due moment the k-th slot of a promise has.
//! Values in, values out: the moment is handed in, nothing reads a clock. Moments in milliseconds.

use crate::forms::{QuotaWindow, Schedule, Strength};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;

/// One week in milliseconds.
const WEEK_MS: u64 = 7 * 86_400_000;
/// One day in milliseconds.
const DAY_MS: u64 = 86_400_000;

/// The purpose of an occurrence's id: the fingerprint of its promise and its window (and its ordinal in a window).
pub const PURPOSE_OCCURRENCE: Purpose = Purpose::new("commitments.occurrence");

/// One slot of a promise: its window, its due moment, and the moment it is made at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub ordinal: u32,
    pub from: Moment,
    pub to: Moment,
    /// `None`: it comes due at no time (an intention, a decision, a promise with no schedule).
    pub due: Option<Moment>,
}

/// Why a schedule cannot hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleFault {
    /// A period or a count of zero, an empty time zone, a window that cannot be reckoned.
    Invalid(&'static str),
    /// A text longer than `commitments.schedule_text_max`.
    TooLong,
    /// A calendar rule, or a week in a time zone other than UTC: no one place for dates expands it.
    NotBuilt,
}

/// The old `validate_schedule`: a period and a count are positive, a text is not empty and within `text_max`.
pub fn check(schedule: &Schedule, text_max: usize) -> Result<(), ScheduleFault> {
    let bounded = |text: &str, what| {
        if text.is_empty() {
            Err(ScheduleFault::Invalid(what))
        } else if text.len() > text_max {
            Err(ScheduleFault::TooLong)
        } else {
            Ok(())
        }
    };
    match schedule {
        Schedule::Once { .. } => Ok(()),
        Schedule::Interval { period_ms: 0, .. } => Err(ScheduleFault::Invalid("an interval's period must be positive")),
        Schedule::Interval { .. } => Ok(()),
        Schedule::Quota { count: 0, .. } => Err(ScheduleFault::Invalid("a quota's count must be positive")),
        Schedule::Quota { window: QuotaWindow::IsoWeek { tz }, .. } => {
            bounded(tz, "a quota window's time zone must not be empty")?;
            // CHOICE[calendar-rule]: the core names no one place for dates; a week is reckoned in UTC only.
            if tz == "UTC" { Ok(()) } else { Err(ScheduleFault::NotBuilt) }
        }
        Schedule::CalendarRule { rule, tz } => {
            bounded(rule, "a calendar rule must not be empty")?;
            bounded(tz, "a calendar rule's time zone must not be empty")?;
            // CHOICE[calendar-rule]: the old evaluator called the engine's calendar module; a pack names no other
            // pack's code and the core has no one place for dates, so a calendar rule is refused with its reason.
            Err(ScheduleFault::NotBuilt)
        }
    }
}

/// Whether the promise comes due at all: only a commitment with a schedule does.
pub fn comes_due(schedule: Option<&Schedule>, strength: Strength) -> bool {
    schedule.is_some() && strength == Strength::Commitment
}

/// The index of the first slot made for a promise made at `at`, with its anchor `anchor` (the make's moment).
/// Interval: the first due moment at or after `at`. Once and quota: 0.
pub fn first_index(schedule: &Schedule, at: Moment) -> u64 {
    match schedule {
        Schedule::Interval { period_ms, anchor } if at.0 > anchor.0 => (at.0 - anchor.0).div_ceil(*period_ms),
        _ => 0,
    }
}

/// The k-th slot of a schedule; `None` past its end (a once has one slot) or past the end of time.
/// `made_at` is the anchor of a quota's first week (the moment the promise was made).
pub fn slot(schedule: &Schedule, k: u64, made_at: Moment) -> Option<Slot> {
    match schedule {
        Schedule::Once { due } => (k == 0).then_some(Slot { ordinal: 0, from: *due, to: *due, due: Some(*due) }),
        Schedule::Interval { period_ms, anchor } => {
            // A point occurrence (the old `point_occurrence`): its window is its due moment.
            let due = Moment(anchor.0.checked_add(k.checked_mul(*period_ms)?)?);
            Some(Slot { ordinal: u32::try_from(k).ok()?, from: due, to: due, due: Some(due) })
        }
        Schedule::Quota { count, .. } => {
            // Every slot of a week has the week as its window and is due at the week's last moment.
            let week = k / u64::from(*count);
            let from = week_start(made_at).checked_add(week.checked_mul(WEEK_MS)?)?;
            let to = from.checked_add(WEEK_MS - 1)?;
            let ordinal = u32::try_from(k % u64::from(*count)).ok()?;
            Some(Slot { ordinal, from: Moment(from), to: Moment(to), due: Some(Moment(to)) })
        }
        Schedule::CalendarRule { .. } => None,
    }
}

/// The moment a slot is made at: a quota's at the start of its week (all its slots at once), any other's
/// `lead_ms` before it is due (saturating: a lead longer than the time since the epoch means "now").
pub fn made_at(schedule: &Schedule, slot: &Slot, lead_ms: u64) -> Moment {
    match schedule {
        Schedule::Quota { .. } => slot.from,
        _ => Moment(slot.due.map_or(slot.from.0, |due| due.0.saturating_sub(lead_ms))),
    }
}

/// The moment a phase is reached: coming due `lead_ms` before due (saturating), due at the due moment, lapsed at
/// the first moment AFTER the window has closed (the old sweep's strict `LifecycleDue.at < now`: at the due moment
/// itself an occurrence is due, not lapsed).
pub fn phase_at(slot_due: Moment, slot_to: Moment, phase: crate::forms::Phase, lead_ms: u64) -> Moment {
    use crate::forms::Phase::{ComingDue, Due, Lapsed};
    match phase {
        ComingDue => Moment(slot_due.0.saturating_sub(lead_ms)),
        Due => slot_due,
        Lapsed => Moment(slot_to.0.max(slot_due.0).saturating_add(1)),
    }
}

/// The first slot a run at `now` may make, from the slot `k` it would go on with. A count in a week takes the
/// week that holds `now` (the old `next_quota_due`: "skipped weeks are never back-filled"); any other schedule
/// goes on at `k`.
pub fn not_before(schedule: &Schedule, k: u64, made_at: Moment, now: Moment) -> u64 {
    match schedule {
        Schedule::Quota { count, .. } => k.max(week_start(now).saturating_sub(week_start(made_at)) / WEEK_MS * u64::from(*count)),
        _ => k,
    }
}

/// The Monday 00:00 UTC on or before `at` (the old `iso_week_window` in UTC: 1970-01-01 was a Thursday, so the
/// day number plus 3, modulo 7, counts days from Monday).
pub fn week_start(at: Moment) -> u64 {
    let days = at.0 / DAY_MS;
    days.saturating_sub((days + 3) % 7) * DAY_MS
}

/// The id of an occurrence: the fingerprint of its promise, its window and its ordinal; never of a job's run.
pub fn occurrence_id(promise: Id, slot: &Slot) -> Id {
    Id::of(PURPOSE_OCCURRENCE, &[&promise.to_stored(), &slot.from.0.to_be_bytes(), &slot.to.0.to_be_bytes(), &slot.ordinal.to_be_bytes()])
}
