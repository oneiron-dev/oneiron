// PORTED FROM crates/oneiron/src/calendar/freebusy.rs @ fc850abbb26
//! Busy-only freebusy projection (CAL-09, C5).
//!
//! This is the one place the Busy-only law is applied: free/transparent and
//! cancelled occurrences are excluded here, so BK-00 and every other consumer
//! receive occupancy and never re-filter. The projection is deliberately
//! detail-free — a [`BusyInterval`] carries no name, description, attendee, or
//! meeting link, and external MCP/SDK DTOs drop even the internal `source`.
//!
//! Interval algebra: the engine's [`TimeRange`] is inclusive on both ends, and
//! a `BusyInterval` is half-open `[start_utc, end_utc)`. All clipping happens
//! in the inclusive domain, and the conversion happens once, in `half_open`,
//! on the clipped result — so an occurrence that runs to `u64::MAX` still
//! projects normally against any window that ends earlier, and the checked
//! conversion fails typed only when the interval actually emitted has no
//! half-open representation.
//!
//! A floating or all-day EVENT names civil time, not an instant
//! (`CalendarEventRow::wall_span`). An all-day EVENT in a zone this engine
//! resolves (`calendar.tz`) occupies its days in that zone (fix list row
//! 17868). Any other occupies the span its civil start and exclusive end
//! cover in some zone, so an all-day EVENT keeps its whole day busy wherever
//! its owner reads it (FIX 7844).
//!
//! Series masters expand inside the query range before busy intervals are
//! merged. Recurrence projection failures propagate; they never silently
//! become an empty busy union.
//!
//! Ported: the pure half of old `freebusy.rs` (the union of rows already read, the merge, the clip). The reads, the
//! receipt and the page of slices under a deadline are the spine's; it calls [`busy_union`] once per slice with
//! the same cursors. The listing of FIX 4777 names the EVENTs kept here; the claims read with each are the spine's.

use std::collections::{BTreeMap, BTreeSet};

use crate::calendar_error::CalendarError;
use crate::event_facts::CalendarEventRow;
use crate::occurrences::{SeriesCursors, occurrences};
use crate::series::TimeRange;
use core_pack_api::rows::memory::EntityId;

/// One busy occupancy interval, half-open `[start_utc, end_utc)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusyInterval {
    /// Inclusive half-open start, Unix seconds.
    pub start_utc: u64,
    /// Exclusive half-open end, Unix seconds.
    pub end_utc: u64,
    /// Deterministic representative EVENT of this interval's merged component.
    pub source: EntityId,
}

/// Normalized, merged, sorted busy union.
pub type BusyUnion = Vec<BusyInterval>;

/// One calendar a read names: by its system, or every calendar (old `CalendarSel`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarSel {
    pub system: Option<String>,
}

/// Refuses a selector that names a blank system (old `query/service.rs` lines 32 to 43).
pub fn validate_selectors(calendars: &[CalendarSel]) -> Result<(), CalendarError> {
    if calendars.iter().any(|selector| selector.system.as_deref().is_some_and(|system| system.trim().is_empty())) {
        return Err(CalendarError::InvalidSelector);
    }
    Ok(())
}

/// Whether an EVENT carried by `systems` is in the named calendars; no selector names every calendar (old
/// `query/service.rs` lines 387 to 398).
#[must_use]
pub fn matches_selectors(systems: &[String], selectors: &[CalendarSel]) -> bool {
    selectors.is_empty()
        || selectors.iter().any(|selector| selector.system.as_ref().is_none_or(|system| systems.contains(system)))
}

/// The EVENTs a busy read takes, read once by the spine (old `PreparedBusy`): every EVENT as written and as its
/// held claims keep it busy, with the exception series this lane may not read.
#[derive(Debug, Clone, Default)]
pub struct BusyRows {
    pub written: Vec<CalendarEventRow>,
    pub held: Vec<CalendarEventRow>,
    /// Every withheld exception series: the written read masks none of them.
    pub all_withheld: BTreeSet<(EntityId, String)>,
    /// The withheld series whose exceptions do not await a confirmation: the held read masks only these.
    pub settled_withheld: BTreeSet<(EntityId, String)>,
}

/// The busy union over `range`, listing in `listed` the EVENTs it keeps (each one of whose occurrences it keeps,
/// and each exception EVENT that masks a series it projected; FIX 4777). Each series expands under `cursors`,
/// which a page's slices share: one for the rows as written and one for the rows as held.
///
/// # Errors
///
/// A recurrence that cannot be projected, and an interval that ends at the last representable second; never an
/// empty union in their place.
pub fn busy_union(
    rows: &BusyRows,
    calendars: &[CalendarSel],
    range: TimeRange,
    mut listed: Option<&mut BTreeSet<EntityId>>,
    cursors: &mut [SeriesCursors; 2],
) -> Result<BusyUnion, CalendarError> {
    validate_selectors(calendars)?;
    let bounds = ordered(range);
    let mut intervals = Vec::new();
    for ((rows, withheld_exception), cursors) in [(&rows.written, &rows.all_withheld), (&rows.held, &rows.settled_withheld)]
        .into_iter()
        .zip(cursors.iter_mut())
    {
        let exceptions: Vec<_> = rows.iter().filter_map(|row| row.facts.exception().cloned()).collect();
        // Each exception EVENT under its master, grouped once (the old code filtered the list for every series).
        let mut masks: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
        if listed.is_some() {
            for row in rows {
                if let Some(exception) = row.facts.exception() {
                    masks.entry(exception.master_ref).or_default().push(row.id);
                }
            }
        }
        for row in rows {
            if !matches_selectors(row.facts.systems(), calendars)
                || !row.facts.blocks_time()
                || row.facts.is_cancelled()
                || row.facts.series_withheld()
            {
                continue;
            }
            if let Some(listed) = listed.as_deref_mut()
                && row.facts.series().is_some()
            {
                listed.extend(masks.get(&row.id).into_iter().flatten().copied());
            }
            for occurrence in occurrences(row, bounds, &exceptions, withheld_exception, cursors)? {
                if let Some(clipped) = clip(occurrence, bounds) {
                    let (start_utc, end_utc) = half_open(clipped)?;
                    if let Some(listed) = listed.as_deref_mut() {
                        listed.insert(row.id);
                    }
                    intervals.push(BusyInterval { start_utc, end_utc, source: row.id });
                }
            }
        }
    }
    Ok(normalize_busy(intervals))
}

/// Sorts, then merges overlapping *and* touching intervals.
///
/// Inputs are already clipped to the query bounds by [`clip`], so this pass
/// only drops empties, sorts, and coalesces. The merged component keeps the
/// lowest id as its representative: a single-source field cannot
/// retain every overlapping EVENT, and a deterministic representative keeps the
/// ratified internal ABI stable while full provenance stays queryable from the
/// underlying EVENTs.
pub fn normalize_busy(mut intervals: Vec<BusyInterval>) -> BusyUnion {
    intervals.retain(|interval| interval.start_utc < interval.end_utc);
    intervals.sort_unstable_by(|left, right| {
        (left.start_utc, left.end_utc, left.source).cmp(&(
            right.start_utc,
            right.end_utc,
            right.source,
        ))
    });

    let mut union: BusyUnion = Vec::with_capacity(intervals.len());
    for interval in intervals {
        match union.last_mut() {
            Some(open) if interval.start_utc <= open.end_utc => {
                open.end_utc = open.end_utc.max(interval.end_utc);
                open.source = open.source.min(interval.source);
            }
            _ => union.push(interval),
        }
    }
    union
}

/// Checked inclusive → half-open conversion of an already-clipped interval.
///
/// Clipping first is load-bearing, not stylistic: an occurrence whose inclusive
/// end is `u64::MAX` has no half-open successor, but its intersection with an
/// ordinary query window almost always does. Converting before clipping fails
/// the *whole* query on one open-ended EVENT — even one the window never
/// touches — so the overflow is raised only when the interval that would
/// actually be emitted is unrepresentable.
fn half_open(range: TimeRange) -> Result<(u64, u64), CalendarError> {
    // The old error was an arithmetic overflow "ends at the last representable second".
    let end = range.end.checked_add(1).ok_or(CalendarError::TimestampOutOfRange { utc: range.end })?;
    Ok((range.start, end))
}

/// Orders a possibly-inverted range, matching the retrieval layer's tolerance
/// for reversed anchors.
const fn ordered(range: TimeRange) -> TimeRange {
    if range.start <= range.end {
        range
    } else {
        TimeRange {
            start: range.end,
            end: range.start,
        }
    }
}

/// Intersects two inclusive intervals, dropping a disjoint result.
///
/// Inclusive on both ends, so a one-second overlap (`start == end`) survives;
/// the half-open conversion happens after, on the clipped result only.
const fn clip(interval: TimeRange, bounds: TimeRange) -> Option<TimeRange> {
    let start = if interval.start > bounds.start {
        interval.start
    } else {
        bounds.start
    };
    let end = if interval.end < bounds.end {
        interval.end
    } else {
        bounds.end
    };
    if start <= end {
        Some(TimeRange { start, end })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claim_values::{CalendarBusyTransparency, CalendarSeriesMasterValue, CalendarStatus, CalendarTimeKind, CalendarTimeKindValue};
    use crate::event_facts::{CalendarClaimValue, Hold, ProjectedClaim, reduce_event_facts};
    use core_pack_api::rows::memory::ClaimId;

    const HOUR: u64 = 3_600;
    /// `2026-01-05T09:00:00Z`.
    const T: u64 = 1_767_603_600;

    fn id(tag: u8) -> EntityId {
        EntityId::of(&[&[tag]])
    }

    fn row(tag: u8, span: (u64, u64), extra: Vec<CalendarClaimValue>, transparency: CalendarBusyTransparency) -> CalendarEventRow {
        let mut values = vec![
            CalendarClaimValue::TimeKind(CalendarTimeKindValue { kind: CalendarTimeKind::Absolute, busy_transparency: transparency }),
            CalendarClaimValue::Passport { system: "work".into(), uid: format!("uid-{tag}"), live: true },
        ];
        values.extend(extra);
        let claims: Vec<ProjectedClaim> = values
            .into_iter()
            .enumerate()
            .map(|(n, value)| ProjectedClaim { id: ClaimId::of(&[&[tag, n as u8]]), value: Some(value), withheld: None, held: false })
            .collect();
        CalendarEventRow::new(id(tag), span, reduce_event_facts(&claims, Hold::Busy).expect("member"))
    }

    #[test]
    fn busy_merges_touching_spans_and_leaves_out_free_and_cancelled_events() {
        let busy = BusyRows {
            written: vec![
                row(1, (T, T + HOUR - 1), vec![], CalendarBusyTransparency::Busy),
                row(2, (T + HOUR, T + 2 * HOUR - 1), vec![], CalendarBusyTransparency::Busy),
                row(3, (T + 4 * HOUR, T + 5 * HOUR - 1), vec![], CalendarBusyTransparency::Free),
                row(4, (T + 6 * HOUR, T + 7 * HOUR - 1), vec![CalendarClaimValue::Status(CalendarStatus::Cancelled)], CalendarBusyTransparency::Busy),
            ],
            ..BusyRows::default()
        };
        let range = TimeRange { start: T, end: T + 24 * HOUR };
        let mut listed = BTreeSet::new();
        let union = busy_union(&busy, &[], range, Some(&mut listed), &mut Default::default()).expect("union");
        assert_eq!(union, [BusyInterval { start_utc: T, end_utc: T + 2 * HOUR, source: id(1).min(id(2)) }]);
        assert_eq!(listed, BTreeSet::from([id(1), id(2)]), "the listing names the EVENTs the union keeps");
        let other = [CalendarSel { system: Some("home".into()) }];
        assert_eq!(busy_union(&busy, &other, range, None, &mut Default::default()).expect("union"), []);
        assert_eq!(busy_union(&busy, &[CalendarSel { system: Some(" ".into()) }], range, None, &mut Default::default()), Err(CalendarError::InvalidSelector));
    }

    #[test]
    fn an_open_ended_event_is_clipped_before_the_half_open_end_and_a_series_expands() {
        let open = row(1, (T, u64::MAX), vec![], CalendarBusyTransparency::Busy);
        let master = CalendarSeriesMasterValue { rrule: "FREQ=DAILY;COUNT=3".into(), dtstart_utc: T + 30 * HOUR, tz: "UTC".into() };
        let daily = row(2, (T + 30 * HOUR, T + 31 * HOUR - 1), vec![CalendarClaimValue::SeriesMaster(master)], CalendarBusyTransparency::Busy);
        let busy = BusyRows { written: vec![open], held: vec![daily], ..BusyRows::default() };
        let range = TimeRange { start: T + 29 * HOUR, end: T + 80 * HOUR };
        let union = busy_union(&busy, &[], range, None, &mut Default::default()).expect("an open end inside no window is no error");
        assert_eq!(union.len(), 1, "the open event covers the window and the daily series inside it");
        assert_eq!((union[0].start_utc, union[0].end_utc), (range.start, range.end + 1));
        let only_daily = BusyRows { written: busy.held.clone(), ..BusyRows::default() };
        let days = busy_union(&only_daily, &[], range, None, &mut Default::default()).expect("union");
        let starts: Vec<u64> = days.iter().map(|interval| interval.start_utc).collect();
        assert_eq!(starts, [T + 30 * HOUR, T + 54 * HOUR, T + 78 * HOUR]);
    }
}
