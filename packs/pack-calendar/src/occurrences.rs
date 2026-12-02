// PORTED FROM crates/oneiron/src/calendar/query/occurrences.rs @ fc850abbb26
//! Windowed occurrences from lane-admitted calendar facts (old `query/occurrences.rs`), and the civil span of an
//! all-day or floating occurrence (old `query/civil.rs`, FIX 17869). Pure: rows, exceptions and the withheld set
//! come from the spine's read. Ported: an expansion's failure is passed on as its own `CalendarError` (the old
//! code turned it into one "projection failed"); a failure is still never an empty answer.
use std::collections::{BTreeMap, BTreeSet};

use crate::calendar_error::CalendarError;
use crate::claim_values::{CalendarSeriesExceptionValue, CalendarSeriesMasterValue};
use crate::event_facts::{CIVIL_REACH_SECS, CalendarEventRow};
use crate::series::{ExpansionCursor, TimeRange, expand_window_carried, mask_master_exceptions};
use crate::tz::{WallTime, utc_to_wall};
use core_pack_api::rows::memory::EntityId;

/// The civil time of an all-day or floating occurrence (FIX 17869), carried
/// on the calendar views beside UTC bounds, which such an occurrence has
/// none of: it happens on its days, or at its wall times. A floating one,
/// or an all-day one in no zone, happens so in whatever zone its reader is
/// in; an all-day one whose calendar names a zone, on its days there (fix
/// list row 17868). (Old `oneiron-verb-wire` `query/civil.rs`.)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarCivilSpan {
    /// `all_day` (dates) or `floating` (wall times in any zone).
    pub time_kind: String,
    /// The first day (`2026-11-06`), or the wall time it starts (`2026-11-06T09:00:00`).
    pub start: String,
    /// The day, or the wall time, it ends before; the start itself for a floating occurrence that names no end.
    pub end: String,
}

/// Where each series' expansion stood when the last slice of a page ended
/// (FIX 16174), so the next slice resumes a counted rule's walk there
/// instead of walking it again from its DTSTART: its prefix is walked once
/// per page. Kept for one page, by the series' EVENT, with the rule and
/// start it was walked on; a cursor whose series changed, or whose slice
/// does not continue it, is dropped.
#[derive(Default)]
pub struct SeriesCursors {
    kept: BTreeMap<EntityId, KeptCursor>,
}

/// One series' kept cursor and the rule and start it walks.
struct KeptCursor {
    master: CalendarSeriesMasterValue,
    cursor: ExpansionCursor,
}

impl SeriesCursors {
    /// The starts `master` (the series of EVENT `id`) has in `window`,
    /// resumed at the cursor the slice before left for it, keeping the
    /// cursor for the slice after, which expands from `next_from`.
    ///
    /// # Errors
    ///
    /// As [`crate::series::expand_window`].
    pub fn expand(
        &mut self,
        id: EntityId,
        master: &CalendarSeriesMasterValue,
        window: TimeRange,
        next_from: Option<u64>,
    ) -> Result<Vec<u64>, CalendarError> {
        let carried = self
            .kept
            .get(&id)
            .filter(|kept| kept.master == *master && kept.cursor.continues(window))
            .map(|kept| kept.cursor);
        let (starts, carry) =
            expand_window_carried(&master.rrule, master.into(), window, carried, next_from)?;
        let Some(carry) = carry else {
            self.kept.remove(&id);
            return Ok(starts);
        };
        if let Some(kept) = self.kept.get_mut(&id).filter(|kept| kept.master == *master) {
            kept.cursor = carry;
        } else {
            self.kept.insert(
                id,
                KeptCursor {
                    master: master.clone(),
                    cursor: carry,
                },
            );
        }
        Ok(starts)
    }
}

/// `row`'s occurrences that can meet `window`. A series expands under
/// `cursors`, which a page's slices share so a counted rule's walk carries
/// from each slice to the next.
pub fn occurrences(
    row: &CalendarEventRow,
    window: TimeRange,
    exceptions: &[CalendarSeriesExceptionValue],
    withheld: &BTreeSet<(EntityId, String)>,
    cursors: &mut SeriesCursors,
) -> Result<Vec<TimeRange>, CalendarError> {
    if row.facts.series_withheld() || row.facts.exception_withheld() {
        return Ok(Vec::new());
    }
    let Some(occurrence) = row.occurred else {
        // A lone floating or all-day EVENT falls within its civil span; a
        // series of them steps its civil starts on the UTC carrier.
        return match row.facts.series() {
            None => Ok(row.wall_span.into_iter().collect()),
            Some(master) => civil_occurrences(row, master, window, exceptions, withheld, cursors),
        };
    };
    let Some(master) = row.facts.series() else {
        // A row under the busy hold whose kind, held, is floating or
        // all-day keeps both its header's interval and its civil span.
        return Ok(std::iter::once(occurrence).chain(row.wall_span).collect());
    };
    if row
        .facts
        .uids()
        .iter()
        .any(|uid| withheld.contains(&(row.id, uid.clone())))
    {
        return Ok(Vec::new());
    }
    let duration = occurrence.end.saturating_sub(occurrence.start);
    let (expanded, reach_before) = anchored_walk(window, duration);
    // The slice after starts the second after this one, and its expansion
    // as far before that as an occurrence lasts.
    let next_from = window
        .end
        .checked_add(1)
        .map(|next| next.saturating_sub(reach_before));
    let mut starts = cursors.expand(row.id, master, expanded, next_from)?;
    for uid in row.facts.uids() {
        starts = mask_master_exceptions(row.id, uid, starts, exceptions);
    }
    Ok(starts
        .into_iter()
        .map(|start| TimeRange {
            start,
            end: start.saturating_add(duration),
        })
        .collect())
}

/// The occurrences of an all-day or floating series that meet `window` (FIX
/// 16568). Its master steps on the UTC carrier, where its date and floating
/// exceptions key too, and each start spans its first occurrence's civil
/// length as the EVENT's projector places it: its days in its zone, or
/// wherever that civil time falls in some zone (fix list row 17868). The
/// series expands under `cursors`, as a timed one does.
fn civil_occurrences(
    row: &CalendarEventRow,
    master: &CalendarSeriesMasterValue,
    window: TimeRange,
    exceptions: &[CalendarSeriesExceptionValue],
    withheld: &BTreeSet<(EntityId, String)>,
    cursors: &mut SeriesCursors,
) -> Result<Vec<TimeRange>, CalendarError> {
    let Some((_, length)) = row.facts.placed_extent() else {
        return Ok(Vec::new());
    };
    if row
        .facts
        .uids()
        .iter()
        .any(|uid| withheld.contains(&(row.id, uid.clone())))
    {
        return Ok(Vec::new());
    }
    Ok(civil_starts(
        row,
        master,
        window,
        exceptions,
        row.facts.uids(),
        length,
        cursors,
    )?
    .into_iter()
    .map(|(_, _, span)| span)
    .collect())
}

/// The range an anchored series' expansion walks for `window`, and how far before the window it begins: back by
/// one occurrence's length.
fn anchored_walk(window: TimeRange, duration: u64) -> (TimeRange, u64) {
    (TimeRange { start: window.start.saturating_sub(duration), end: window.end }, duration)
}

/// The range a civil series' expansion walks for `window`, and how far before the window it begins: back by the
/// civil length and the reach of the zones, forward by that reach.
fn civil_walk(master: &CalendarSeriesMasterValue, window: TimeRange, length: u64) -> (TimeRange, u64) {
    let (east, west) = CIVIL_REACH_SECS;
    // A zone's starts sit up to a day of offsets off their civil times.
    let slack = if master.tz.eq_ignore_ascii_case("UTC") { 0 } else { east + west };
    let reach_before = length.saturating_add(west).saturating_add(slack);
    (TimeRange { start: window.start.saturating_sub(reach_before), end: window.end.saturating_add(east).saturating_add(slack) }, reach_before)
}

/// The range the expansion of `row`'s series really walks for `window`: the one place that says so, for the walk
/// itself and for a read that bounds it. `None` for a row with no series, or a civil one with no extent.
#[must_use]
pub fn walked_range(row: &CalendarEventRow, window: TimeRange) -> Option<TimeRange> {
    let master = row.facts.series()?;
    match row.occurred {
        Some(occurrence) => Some(anchored_walk(window, occurrence.end.saturating_sub(occurrence.start)).0),
        None => row.facts.placed_extent().map(|(_, length)| civil_walk(master, window, length).0),
    }
}

/// The starts of an all-day or floating series whose span meets `window`,
/// each as its recurrence key, its civil start on the UTC carrier and its
/// span as the EVENT's projector places it (fix list row 17868), the
/// exceptions of `uids` masked; `length` is its civil length. Candidates
/// are taken across every zone's reach, a superset of any one zone's days.
/// A master seeded in a zone (a dated `DTSTART` with a `TZID`) keys its
/// starts as instants, read back to their civil times here. The series
/// expands under `cursors`, which a page's slices share (FIX 16174).
pub fn civil_starts(
    row: &CalendarEventRow,
    master: &CalendarSeriesMasterValue,
    window: TimeRange,
    exceptions: &[CalendarSeriesExceptionValue],
    uids: &[String],
    length: u64,
    cursors: &mut SeriesCursors,
) -> Result<Vec<(u64, u64, TimeRange)>, CalendarError> {
    let failed = || CalendarError::InvalidWallTime;
    let zoned = !master.tz.eq_ignore_ascii_case("UTC");
    let (expanded, reach_before) = civil_walk(master, window, length);
    // The slice after starts the second after this one, and its expansion
    // as far before that as this one's.
    let next_from = window
        .end
        .checked_add(1)
        .map(|next| next.saturating_sub(reach_before));
    let mut starts = cursors.expand(row.id, master, expanded, next_from)?;
    for uid in uids {
        starts = mask_master_exceptions(row.id, uid, starts, exceptions);
    }
    let projector = row.facts.civil_projector();
    let mut kept = Vec::with_capacity(starts.len());
    for start in starts {
        let civil = if zoned {
            let wall = utc_to_wall(start, &master.tz)?;
            carrier_seconds(&wall).ok_or_else(failed)?
        } else {
            start
        };
        if let Some(span) = projector.span(civil, length)
            && span.start <= window.end
            && window.start <= span.end
        {
            kept.push((start, civil, span));
        }
    }
    Ok(kept)
}

/// Each occurrence of a floating or all-day EVENT that meets `window`, its
/// UTC span with its civil span (FIX 17869): its days in its zone, or its
/// envelope (fix list row 17868). `None` for an EVENT anchored at an
/// instant. A lone one is its own one occurrence; a series expands under
/// `cursors`, which a page's slices share (FIX 16174).
pub fn civil_occurrences_named(
    row: &CalendarEventRow,
    window: TimeRange,
    exceptions: &[CalendarSeriesExceptionValue],
    withheld: &BTreeSet<(EntityId, String)>,
    cursors: &mut SeriesCursors,
) -> Result<Option<Vec<(TimeRange, CalendarCivilSpan)>>, CalendarError> {
    if row.occurred.is_some() {
        return Ok(None);
    }
    let Some((first, length)) = row.facts.civil_extent() else {
        return Ok(None);
    };
    if row.facts.series_withheld() || row.facts.exception_withheld() {
        return Ok(Some(Vec::new()));
    }
    let starts: Vec<(u64, TimeRange)> = match row.facts.series() {
        None => row
            .facts
            .civil_projector()
            .span(first, length)
            .map(|span| (first, span))
            .into_iter()
            .collect(),
        Some(_)
            if row
                .facts
                .uids()
                .iter()
                .any(|uid| withheld.contains(&(row.id, uid.clone()))) =>
        {
            Vec::new()
        }
        Some(master) => civil_starts(
            row,
            master,
            window,
            exceptions,
            row.facts.uids(),
            length,
            cursors,
        )?
        .into_iter()
        .map(|(_, civil, span)| (civil, span))
        .collect(),
    };
    let all_day = row.facts.civil_all_day();
    let duration = row.facts.civil_duration();
    Ok(Some(
        starts
            .into_iter()
            .filter_map(|(start, span)| {
                civil_span(all_day, start, duration).map(|named| (span, named))
            })
            .collect(),
    ))
}

/// A zone's wall time read on the UTC carrier: its civil fields as UTC.
fn carrier_seconds(wall: &WallTime) -> Option<u64> {
    // The one conversion of the crate (`series::civil_start_key`), over the zone's wall time's own fields.
    crate::series::civil_start_key(crate::claim_values::CalendarWallTimeValue { y: wall.y, mo: wall.mo, d: wall.d, h: wall.h, mi: wall.mi, s: wall.s })
}

/// The civil span of an occurrence starting at `start`, a key on the UTC
/// carrier (civil fields read as UTC), `duration` seconds of civil time to
/// its exclusive end; with no duration it ends where it starts.
pub fn civil_span(
    all_day: bool,
    start: u64,
    duration: Option<u64>,
) -> Option<CalendarCivilSpan> {
    let end = start.checked_add(duration.unwrap_or(0))?;
    let format = if all_day {
        "%Y-%m-%d"
    } else {
        "%Y-%m-%dT%H:%M:%S"
    };
    let civil = |seconds: u64| {
        chrono::DateTime::from_timestamp(i64::try_from(seconds).ok()?, 0)
            .map(|at| at.format(format).to_string())
    };
    Some(CalendarCivilSpan {
        time_kind: if all_day { "all_day" } else { "floating" }.to_owned(),
        start: civil(start)?,
        end: civil(end)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claim_values::{CalendarBusyTransparency, CalendarTimeKind, CalendarTimeKindValue, CalendarWallTimeValue};
    use crate::event_facts::{CalendarClaimValue, CalendarFactKind, Hold, ProjectedClaim, reduce_event_facts};
    use core_pack_api::rows::memory::ClaimId;

    const DAY: u64 = 86_400;
    /// `2026-01-05T09:00:00Z`, a Monday.
    const JAN_05_0900Z: u64 = 1_767_603_600;

    fn id(tag: u8) -> EntityId {
        EntityId::of(&[&[tag]])
    }

    fn claim(tag: u8) -> ClaimId {
        ClaimId::of(&[&[tag]])
    }

    fn admitted(tag: u8, value: CalendarClaimValue) -> ProjectedClaim {
        ProjectedClaim { id: claim(tag), value: Some(value), withheld: None, held: false }
    }

    fn withheld(tag: u8, fact: CalendarFactKind) -> ProjectedClaim {
        ProjectedClaim { id: claim(tag), value: None, withheld: Some(fact), held: false }
    }

    fn kind(kind: CalendarTimeKind, busy_transparency: CalendarBusyTransparency) -> CalendarClaimValue {
        CalendarClaimValue::TimeKind(CalendarTimeKindValue { kind, busy_transparency })
    }

    #[test]
    fn a_withheld_fact_fails_closed_and_an_absent_one_takes_the_default() {
        // Absent: CAL-00's defaults (busy, not cancelled, origin dreamer).
        let facts = reduce_event_facts(&[admitted(1, CalendarClaimValue::Other)], Hold::Raw).expect("a member");
        assert!(facts.blocks_time() && !facts.is_cancelled());
        assert_eq!(facts.origin(), Some(crate::claim_values::CalendarOrigin::Dreamer));
        // Withheld: never the default; toward non-busy and cancelled, and no origin.
        let claims = [
            admitted(1, CalendarClaimValue::Other),
            withheld(2, CalendarFactKind::TimeKind),
            withheld(3, CalendarFactKind::Status),
            withheld(4, CalendarFactKind::Origin),
        ];
        let facts = reduce_event_facts(&claims, Hold::Raw).expect("a member");
        assert!(!facts.blocks_time() && facts.is_cancelled());
        assert_eq!(facts.origin(), None);
        // A lane that reads no calendar claim on the EVENT sees no calendar EVENT.
        assert_eq!(reduce_event_facts(&[withheld(2, CalendarFactKind::TimeKind)], Hold::Raw), None);
    }

    #[test]
    fn a_held_claim_frees_no_time_under_busy_and_counts_for_nothing_when_settled() {
        let free = ProjectedClaim { held: true, ..admitted(1, kind(CalendarTimeKind::Absolute, CalendarBusyTransparency::Free)) };
        let busy = reduce_event_facts(std::slice::from_ref(&free), Hold::Busy).expect("held keeps membership under busy");
        assert!(busy.blocks_time(), "a held free kind reads as the busy default");
        assert_eq!(reduce_event_facts(std::slice::from_ref(&free), Hold::Settled), None);
        assert!(!reduce_event_facts(&[free], Hold::Raw).expect("raw reads it").blocks_time());
    }

    #[test]
    fn the_lowest_claim_id_decides_a_single_fact_and_uids_are_one_series_fix_9653() {
        let (low, high) = if claim(1) < claim(2) { (1, 2) } else { (2, 1) };
        let claims = [
            admitted(high, kind(CalendarTimeKind::Absolute, CalendarBusyTransparency::Busy)),
            admitted(low, kind(CalendarTimeKind::Absolute, CalendarBusyTransparency::Free)),
            admitted(5, CalendarClaimValue::Passport { system: "b".into(), uid: "u-1".into(), live: true }),
            admitted(6, CalendarClaimValue::Passport { system: "a".into(), uid: "u-1".into(), live: true }),
            admitted(7, CalendarClaimValue::Passport { system: "c".into(), uid: "u-2".into(), live: false }),
        ];
        let facts = reduce_event_facts(&claims, Hold::Raw).expect("a member");
        assert!(!facts.blocks_time(), "the lower id's free transparency decides, whatever the order");
        assert_eq!(facts.uids(), ["u-1".to_owned()]);
        assert_eq!(facts.systems(), ["a".to_owned(), "b".to_owned()]);
    }

    #[test]
    fn a_weekly_series_masks_its_own_exception_and_a_withheld_series_has_none() {
        let master = CalendarSeriesMasterValue { rrule: "FREQ=WEEKLY".into(), dtstart_utc: JAN_05_0900Z, tz: "UTC".into() };
        let claims = [
            admitted(1, kind(CalendarTimeKind::Absolute, CalendarBusyTransparency::Busy)),
            admitted(2, CalendarClaimValue::SeriesMaster(master)),
            admitted(3, CalendarClaimValue::Passport { system: "ics".into(), uid: "weekly".into(), live: true }),
        ];
        let row = CalendarEventRow::new(id(9), (JAN_05_0900Z, JAN_05_0900Z + 3_599), reduce_event_facts(&claims, Hold::Raw).expect("member"));
        let exception = CalendarSeriesExceptionValue { master_ref: id(9), uid: "weekly".into(), original_start_utc: JAN_05_0900Z + 7 * DAY };
        let window = TimeRange { start: JAN_05_0900Z, end: JAN_05_0900Z + 21 * DAY - 1 };
        let spans = occurrences(&row, window, &[exception], &BTreeSet::new(), &mut SeriesCursors::default()).expect("expands");
        let starts: Vec<u64> = spans.iter().map(|span| span.start).collect();
        assert_eq!(starts, [JAN_05_0900Z, JAN_05_0900Z + 14 * DAY], "the exception replaces one occurrence");
        assert!(spans.iter().all(|span| span.end - span.start == 3_599), "each occurrence keeps the master's length");
        let withheld = BTreeSet::from([(id(9), "weekly".to_owned())]);
        assert_eq!(occurrences(&row, window, &[], &withheld, &mut SeriesCursors::default()).expect("answers"), []);
    }

    #[test]
    fn an_all_day_event_spans_its_day_in_its_zone_or_every_zone_fix_17868_17869() {
        let day = CalendarWallTimeValue { y: 2026, mo: 1, d: 5, h: 0, mi: 0, s: 0 };
        let next = CalendarWallTimeValue { d: 6, ..day };
        let all_day = |zone: Option<&str>| {
            let mut claims = vec![
                admitted(1, kind(CalendarTimeKind::AllDay, CalendarBusyTransparency::Busy)),
                admitted(2, CalendarClaimValue::WallTime(day, Some(next))),
            ];
            claims.extend(zone.map(|zone| admitted(3, CalendarClaimValue::Tz(zone.into()))));
            CalendarEventRow::new(id(9), (0, 0), reduce_event_facts(&claims, Hold::Raw).expect("member"))
        };
        let midnight = JAN_05_0900Z - 9 * 3_600;
        // Tokyo is UTC+9: its day starts nine hours before UTC's.
        let tokyo = all_day(Some("Asia/Tokyo"));
        assert_eq!(tokyo.occurred, None);
        assert_eq!(tokyo.wall_span, Some(TimeRange { start: midnight - 9 * 3_600, end: midnight + DAY - 9 * 3_600 - 1 }));
        // No zone: the day in every zone, from UTC+14 to UTC-12.
        let anywhere = all_day(None);
        assert_eq!(anywhere.wall_span, Some(TimeRange { start: midnight - 14 * 3_600, end: midnight + DAY - 1 + 12 * 3_600 }));
        let named = civil_span(true, midnight, anywhere.facts.civil_duration()).expect("named");
        assert_eq!((named.time_kind.as_str(), named.start.as_str(), named.end.as_str()), ("all_day", "2026-01-05", "2026-01-06"));
    }
}
