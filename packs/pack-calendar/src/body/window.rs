// PORTED FROM crates/oneiron/src/calendar/query/service.rs @ fc850abbb26
//! The reads over a window: occurrences and busy time, worked out at each read and never stored (CAL-I9).
//!
//! Old code: `crates/oneiron/src/calendar/query/service.rs`, `window.rs` and `pages.rs` (a window is walked in
//! slices and answered page by page), `freebusy.rs` (busy is merged spans from an event's time and its
//! transparency). The rules kept: a cancelled event and a free one block no time; an exception replaces one
//! occurrence of its series; a window is never answered short without saying so (`next`). The page ended at a
//! deadline read from the clock; here it ends after a number of slices, and the caller asks again with `next`.

use super::event::{EventState, anchored_span, load_all};
use super::{Call, bad_value, done, refuse};
use crate::busy::{BusyInterval, BusyRows, CalendarSel, busy_union, normalize_busy};
use crate::claim_values::{CalendarSeriesExceptionValue, CalendarTimeKind};
use crate::event_facts::CalendarEventRow;
use crate::forms::{Busy, BusyQuery, BusySpan, InstantSeen, OccurrenceSeen, Occurrences, OccurrencesQuery, WallClock};
use crate::occurrences::{SeriesCursors, occurrences};
use crate::series::{EXPANSION_SCAN_CHECK_STEPS, TimeRange, expand_window_page};
use crate::tz::{MAX_SUPPORTED_UTC, ResolvedTimeZone, WallTime, utc_to_wall, wall_to_utc};
use crate::words;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::Batch;
use std::collections::BTreeSet;

/// The seconds of one slice of a window: a series is expanded over one slice at a time, so the walk of a rule is
/// bounded by a span the pack chose and not by the window the caller named. A constant of the algorithm.
const SLICE_SECS: u64 = 35 * 86_400;
/// The slices of one page: about sixteen months. Past it the answer names where the next page starts.
const PAGE_SLICES: u64 = 14;

/// The zone of an answer, resolved once.
struct AnswerZone<'a> {
    name: &'a str,
    zone: ResolvedTimeZone,
}

impl<'a> AnswerZone<'a> {
    fn new(name: &'a str) -> Result<Self, Refusal> {
        Ok(AnswerZone { name, zone: ResolvedTimeZone::new(name).map_err(bad_value)? })
    }

    /// One instant on the wall of the zone, with the zone's offset at it.
    fn instant(&self, utc: u64) -> Result<InstantSeen, Refusal> {
        let wall = utc_to_wall(utc, self.name).map_err(bad_value)?;
        let offset_minutes = self.zone.offset_minutes_at(utc).ok_or_else(|| refuse(words::BAD_VALUE, "the instant is outside the supported range"))?;
        Ok(InstantSeen { utc, wall: WallClock { y: wall.y, mo: wall.mo, d: wall.d, h: wall.h, mi: wall.mi, s: wall.s }, offset_minutes })
    }
}

/// The slices of this page of the window, and where the next page starts.
pub(crate) fn page(from: u64, to: u64, cursor: Option<&[u8]>) -> Result<(Vec<TimeRange>, Option<Vec<u8>>), Refusal> {
    if from > to || to > MAX_SUPPORTED_UTC {
        return Err(refuse(words::BAD_VALUE, "a window runs from its first second to its last, inside the supported range"));
    }
    let start = match cursor {
        None => from,
        Some(bytes) => {
            let at = <[u8; 8]>::try_from(bytes).map(u64::from_be_bytes).map_err(|_| refuse(words::BAD_VALUE, "the cursor is not one this read gave"))?;
            if at <= from || at > to {
                return Err(refuse(words::BAD_VALUE, "the cursor is not one this read gave for this window"));
            }
            at
        }
    };
    let mut slices = Vec::new();
    let mut at = start;
    for _ in 0..PAGE_SLICES {
        let end = at.saturating_add(SLICE_SECS - 1).min(to);
        slices.push(TimeRange { start: at, end });
        if end == to {
            return Ok((slices, None));
        }
        at = end + 1;
    }
    Ok((slices, Some(at.to_be_bytes().to_vec())))
}

/// The recurrence steps one series may take in one slice: the old code's scan check (100,000 steps), here a
/// ceiling. A read first walks each series' slice as a page under this budget; a series the budget ends (a rule
/// that steps by the second over weeks) refuses the read by the ceiling's name, so the walk of a rule that a
/// caller or an imported text chose is bounded in every read.
const SLICE_STEPS_AT_MOST: usize = EXPANSION_SCAN_CHECK_STEPS;

fn check_steps(row: &CalendarEventRow, slice: TimeRange) -> Result<(), Refusal> {
    let Some(master) = row.facts.series() else { return Ok(()) };
    // The widest slice the walk below takes for this row: back by an occurrence's length, and by a day for civil time.
    let reach = row.occurred.map_or(crate::event_facts::CIVIL_REACH_SECS.0 + 86_400, |occurred| occurred.end.saturating_sub(occurred.start));
    let widest = TimeRange { start: slice.start.saturating_sub(reach), end: slice.end };
    match expand_window_page(&master.rrule, master.into(), widest, None, SLICE_STEPS_AT_MOST) {
        Ok(page) if page.resume.is_some() => Err(refuse(words::SERIES_TOO_DENSE, format!("the series of event {} takes more than {SLICE_STEPS_AT_MOST} recurrence steps in {} days of the window: this read walks no series past that ceiling", row.id.0.to_hex(), SLICE_SECS / 86_400))),
        // What the rule itself refuses is told by the walk below, in its own words.
        _ => Ok(()),
    }
}

/// The rows a window read takes: every event shown at the place whose facts are believed, with its state.
fn rows(call: &Call) -> Vec<(EventState, CalendarEventRow)> {
    load_all(call).into_iter().filter_map(|event| event.row().map(|row| (event, row))).collect()
}

/// The span of a lone event in civil time, placed in the zone the caller named: a floating event happens at its
/// wall time in the reader's zone, and an all-day one on its days there when it names no zone of its own.
fn civil_in_zone(event: &EventState, zone: &str) -> Option<TimeRange> {
    let kind = event.time_kind()?.kind;
    let own_zone = event.believed().any(|fact| matches!(fact, crate::claim_text::Fact::Tz(_)));
    if event.has_series() || !(kind == CalendarTimeKind::Floating || (kind == CalendarTimeKind::AllDay && !own_zone)) {
        return None;
    }
    let (start, end) = event.wall_time()?;
    let at = |wall: crate::claim_values::CalendarWallTimeValue| wall_to_utc(&WallTime { y: wall.y, mo: wall.mo, d: wall.d, h: wall.h, mi: wall.mi, s: wall.s }, zone).ok();
    let (first, last) = anchored_span(at(start)?, end.and_then(at));
    Some(TimeRange { start: first, end: last })
}

/// `calendar.occurrences`.
pub(crate) fn occurrences_in(call: &Call, query: OccurrencesQuery) -> Result<Answer, Refusal> {
    let zone = AnswerZone::new(&query.zone)?;
    let (slices, next) = page(query.from_utc, query.to_utc, query.cursor.as_deref())?;
    let rows = rows(call);
    let exceptions: Vec<CalendarSeriesExceptionValue> = rows.iter().filter_map(|(_, row)| row.facts.exception().cloned()).collect();
    let nothing_withheld = BTreeSet::new();
    let mut cursors = SeriesCursors::default();
    let mut found: Vec<(u64, EntityId, u64, bool)> = Vec::new();
    let first_start = slices.first().map_or(query.from_utc, |slice| slice.start);
    for slice in &slices {
        for (event, row) in &rows {
            if query.event.is_some_and(|only| only != row.id.0) || row.facts.is_cancelled() {
                continue;
            }
            let all_day = event.time_kind().is_some_and(|kind| kind.kind == CalendarTimeKind::AllDay);
            let spans = match civil_in_zone(event, &query.zone) {
                Some(span) => vec![span],
                None => {
                    check_steps(row, *slice)?;
                    occurrences(row, *slice, &exceptions, &nothing_withheld, &mut cursors).map_err(bad_value)?
                }
            };
            for span in spans {
                // An occurrence is told in the slice its start lies in; one that began before the page, in its first.
                let meets = span.start <= slice.end && span.end >= slice.start;
                let told_here = span.start >= slice.start || (slice.start == first_start && query.cursor.is_none());
                if meets && told_here {
                    found.push((span.start, row.id, span.end, all_day));
                }
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    let items = found.into_iter().map(|(start, event, end, all_day)| Ok(OccurrenceSeen { event: event.0, start: zone.instant(start)?, end: zone.instant(end)?, all_day })).collect::<Result<Vec<_>, Refusal>>()?;
    done(&Occurrences { zone: query.zone.clone(), items, next }, Batch::new())
}

/// `calendar.busy`: merged spans, no id and no title.
pub(crate) fn busy_in(call: &Call, query: BusyQuery) -> Result<Answer, Refusal> {
    let zone = AnswerZone::new(&query.zone)?;
    let (slices, next) = page(query.from_utc, query.to_utc, query.cursor.as_deref())?;
    let selectors = super::event::systems_of(call, &query.accounts)?.into_iter().map(|system| CalendarSel { system: Some(system) }).collect::<Vec<_>>();
    // The calendars the caller named, before any expansion and before any ceiling: a calendar that was not asked
    // for never refuses the answer.
    let all = rows(call).into_iter().filter(|(_, row)| crate::busy::matches_selectors(row.facts.systems(), &selectors));
    // Every interval is cut to the page being answered, so a resumed page repeats nothing of the page before.
    let (page_start, page_end) = (slices.first().map_or(query.from_utc, |slice| slice.start), slices.last().map_or(query.to_utc, |slice| slice.end));
    let mut civil: Vec<BusyInterval> = Vec::new();
    let mut written = Vec::new();
    for (event, row) in all {
        match civil_in_zone(&event, &query.zone) {
            // A lone event in civil time is busy where it falls in the caller's zone.
            Some(span) if row.facts.blocks_time() && !row.facts.is_cancelled() => {
                let (first, last) = (span.start.max(page_start), span.end.min(page_end));
                if first <= last {
                    civil.push(BusyInterval { start_utc: first, end_utc: last + 1, source: row.id });
                }
            }
            Some(_) => {}
            None => written.push(row),
        }
    }
    let busy_rows = BusyRows { written, ..BusyRows::default() };
    let mut cursors = [SeriesCursors::default(), SeriesCursors::default()];
    let mut intervals = civil;
    for slice in &slices {
        for row in busy_rows.written.iter().filter(|row| row.facts.blocks_time() && !row.facts.is_cancelled()) {
            check_steps(row, *slice)?;
        }
        intervals.extend(busy_union(&busy_rows, &selectors, *slice, None, &mut cursors).map_err(bad_value)?);
    }
    let spans = normalize_busy(intervals).into_iter().filter(|interval| interval.start_utc <= page_end).map(|interval| Ok(BusySpan { start: zone.instant(interval.start_utc)?, end: zone.instant((interval.end_utc - 1).min(page_end))? })).collect::<Result<Vec<_>, Refusal>>()?;
    done(&Busy { zone: query.zone.clone(), spans, next }, Batch::new())
}
