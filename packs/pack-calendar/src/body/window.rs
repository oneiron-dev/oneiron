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
use crate::forms::{Busy, BusyQuery, BusySpan, CivilSeen, InstantSeen, OccurrenceSeen, Occurrences, OccurrencesQuery, TitleSeen, Titles, WallClock};
use crate::occurrences::{CalendarCivilSpan, SeriesCursors, civil_occurrences_named, occurrences, walked_range};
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

/// A cursor: the first second of the next page, then a mark of the window it was given for, so that it is a
/// place in that window and in no other.
fn cursor_of(from: u64, to: u64, at: u64) -> Vec<u8> {
    let mark = core_pack_api::base::fingerprint::Id::of(crate::purposes::CURSOR, &[&from.to_be_bytes(), &to.to_be_bytes()]);
    [at.to_be_bytes().as_slice(), &mark.as_bytes()[..8]].concat()
}

/// The slices of this page of the window, and where the next page starts.
pub(crate) fn page(from: u64, to: u64, cursor: Option<&[u8]>) -> Result<(Vec<TimeRange>, Option<Vec<u8>>), Refusal> {
    if from > to || to > MAX_SUPPORTED_UTC {
        return Err(refuse(words::BAD_VALUE, "a window runs from its first second to its last, inside the supported range"));
    }
    let start = match cursor {
        None => from,
        Some(bytes) => {
            let at = bytes.get(..8).and_then(|at| <[u8; 8]>::try_from(at).ok()).map(u64::from_be_bytes).ok_or_else(|| refuse(words::BAD_VALUE, "the cursor is not one this read gave"))?;
            if at <= from || at > to || bytes != cursor_of(from, to, at) {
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
    Ok((slices, Some(cursor_of(from, to, at))))
}

/// The recurrence steps one series may take in one slice: the old code's scan check (100,000 steps), here the
/// budget of one page. The budget is measured over the very range the expansion walks (`walked_range`), so the
/// walk of a rule that a caller or an imported text chose is bounded in every read.
const SLICE_STEPS_AT_MOST: usize = EXPANSION_SCAN_CHECK_STEPS;

/// Where the page ends inside `slice` so that the series of `row` walks no more than its budget: `None` when it
/// walks the whole slice within it. A page that ends so answers what was walked, and its cursor names the instant
/// the next page starts at: a dense series ends a page early, it does not refuse the read.
fn budget_cut(row: &CalendarEventRow, slice: TimeRange) -> Result<Option<u64>, Refusal> {
    let (Some(master), Some(walked)) = (row.facts.series(), walked_range(row, slice)) else { return Ok(None) };
    let Ok(page) = expand_window_page(&master.rrule, master.into(), walked, None, SLICE_STEPS_AT_MOST) else {
        // What the rule itself refuses is told by the walk, in its own words.
        return Ok(None);
    };
    let Some(resume) = page.resume else { return Ok(None) };
    // The walk of the shortened slice ends where this one ended: back by what the walk reaches past a slice's end.
    let cut = resume.from.saturating_sub(walked.end.saturating_sub(slice.end));
    if cut <= slice.start {
        // The budget ended before the slice's first second (a counted rule far from its start, or a rule that
        // steps by the second across the reach of a civil time): no instant of this page can be named.
        return Err(refuse(words::SERIES_TOO_DENSE, format!("the series of event {} takes more than {SLICE_STEPS_AT_MOST} recurrence steps before the first second of this page: this read walks no series past that ceiling", row.id.0.to_hex())));
    }
    Ok((cut <= slice.end).then_some(cut))
}

/// The slice as this page walks it: cut where the first series ends its budget, with the cursor of the next page.
fn within_budget<'r>(rows: impl Iterator<Item = &'r CalendarEventRow>, slice: TimeRange, window: (u64, u64)) -> Result<(TimeRange, Option<Vec<u8>>), Refusal> {
    let mut cut: Option<u64> = None;
    for row in rows {
        if let Some(at) = budget_cut(row, slice)? {
            cut = Some(cut.map_or(at, |earlier| earlier.min(at)));
        }
    }
    Ok(cut.map_or((slice, None), |at| (TimeRange { start: slice.start, end: at - 1 }, Some(cursor_of(window.0, window.1, at)))))
}

/// The rows a window read takes: every event shown at the place whose facts are believed, with its state.
fn rows(call: &Call) -> Vec<(EventState, CalendarEventRow)> {
    load_all(call).into_iter().filter_map(|event| event.row().map(|row| (event, row))).collect()
}

/// True for a detached occurrence that VANISHED from its source: it is cancelled, and every inbound passport that
/// stands on it says absent. Its mask goes with the absence that ended it, so the master's own occurrence is told
/// and busy again (old `ingest/admission.rs`: the exception's mask is retracted with the absence's cancel). An
/// occurrence its source still carries as cancelled, or one a person cancelled here, keeps masking.
fn masks_nothing(event: &EventState, row: &CalendarEventRow) -> bool {
    let mut carried = event.claims.iter().filter(|claim| claim.believed && claim.imported).filter_map(|claim| if let crate::claim_text::Fact::Passport(value) = &claim.fact { (!value.outbound).then_some(value.present) } else { None }).peekable();
    row.facts.exception().is_some() && row.facts.is_cancelled() && carried.peek().is_some() && carried.all(|present| !present)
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

/// One occurrence a page of a window holds: its start, its event, its last second, whether it is all day.
type Found = (u64, EntityId, u64, bool);

/// `calendar.occurrences`.
pub(crate) fn occurrences_in(call: &Call, query: OccurrencesQuery) -> Result<Answer, Refusal> {
    let (zone, found, next, _, said) = walked(call, &query)?;
    let civil = civil_of(&found, &said);
    let items = found.into_iter().map(|(start, event, end, all_day)| Ok(OccurrenceSeen { event: event.0, start: zone.instant(start)?, end: zone.instant(end)?, all_day })).collect::<Result<Vec<_>, Refusal>>()?;
    done(&Occurrences { zone: query.zone.clone(), items, next, civil }, Batch::new())
}

/// `calendar.titles`: the occurrences of a window, each with its event's title and its times; no description, no
/// attendee, no link. The same walk and the same pages as `calendar.occurrences`.
pub(crate) fn titles_in(call: &Call, query: OccurrencesQuery) -> Result<Answer, Refusal> {
    let (zone, found, next, rows, said) = walked(call, &query)?;
    let civil = civil_of(&found, &said);
    // The title of each event that has an occurrence on the page: one pass over the page, one over the events.
    let on_page: BTreeSet<EntityId> = found.iter().map(|(_, event, _, _)| *event).collect();
    let titles: std::collections::BTreeMap<EntityId, String> = rows.into_iter().filter(|(event, _)| on_page.contains(&event.id)).map(|(event, _)| (event.id, event.body.label)).collect();
    let items = found.into_iter().map(|(start, event, end, all_day)| Ok(TitleSeen { event: event.0, start: zone.instant(start)?, end: zone.instant(end)?, all_day, title: titles.get(&event).cloned().unwrap_or_default() })).collect::<Result<Vec<_>, Refusal>>()?;
    done(&Titles { zone: query.zone.clone(), items, next, civil }, Batch::new())
}

/// The old read's rule (FIX 17869): an occurrence in civil time is told with its days or its wall times, as they
/// were said. One line for each of `found` that is in civil time, by its place in the list.
fn civil_of(found: &[Found], said: &CivilSaid) -> Vec<CivilSeen> {
    let line = |(item, (start, event, _, _)): (usize, &Found)| said.get(&(*event, *start)).map(|civil| CivilSeen { item: u32::try_from(item).unwrap_or(u32::MAX), time_kind: civil.time_kind.clone(), start: civil.start.clone(), end: civil.end.clone() });
    found.iter().enumerate().filter_map(line).collect()
}

/// The civil time of the occurrences of a page, by event and by the first second of the span that tells it.
type CivilSaid = std::collections::BTreeMap<(EntityId, u64), CalendarCivilSpan>;

/// One page of the occurrences of a window, in order of start and then of event, with the cursor of the next page,
/// the events the walk read (the titles read takes their names from them), and the civil time of each occurrence
/// that is in civil time.
#[allow(clippy::type_complexity)]
fn walked<'q>(call: &Call, query: &'q OccurrencesQuery) -> Result<(AnswerZone<'q>, Vec<Found>, Option<Vec<u8>>, Vec<(EventState, CalendarEventRow)>, CivilSaid), Refusal> {
    let zone = AnswerZone::new(&query.zone)?;
    let (slices, mut next) = page(query.from_utc, query.to_utc, query.cursor.as_deref())?;
    let rows = rows(call);
    // Every exception masks its series' occurrence, a cancelled one too; not one that vanished from its source.
    let exceptions: Vec<CalendarSeriesExceptionValue> = rows.iter().filter(|(event, row)| !masks_nothing(event, row)).filter_map(|(_, row)| row.facts.exception().cloned()).collect();
    // The one event asked for, and nothing cancelled, before any expansion and any budget.
    let rows: Vec<(EventState, CalendarEventRow)> = rows.into_iter().filter(|(_, row)| !(query.event.is_some_and(|only| only != row.id.0) || row.facts.is_cancelled())).collect();
    let nothing_withheld = BTreeSet::new();
    let (mut cursors, mut civil_cursors) = (SeriesCursors::default(), SeriesCursors::default());
    let mut said = CivilSaid::new();
    let mut found: Vec<(u64, EntityId, u64, bool)> = Vec::new();
    let first_start = slices.first().map_or(query.from_utc, |slice| slice.start);
    for slice in &slices {
        let (slice, cut) = within_budget(rows.iter().filter(|(event, _)| civil_in_zone(event, &query.zone).is_none()).map(|(_, row)| row), *slice, (query.from_utc, query.to_utc))?;
        let slice = &slice;
        for (event, row) in &rows {
            let all_day = event.time_kind().is_some_and(|kind| kind.kind == CalendarTimeKind::AllDay);
            // The civil time as it was said: of the one occurrence of a lone event, of each occurrence of a series.
            let named = civil_occurrences_named(row, *slice, &exceptions, &nothing_withheld, &mut civil_cursors).map_err(bad_value)?.unwrap_or_default();
            let spans = match civil_in_zone(event, &query.zone) {
                Some(span) => {
                    said.extend(named.first().map(|(_, civil)| ((row.id, span.start), civil.clone())));
                    vec![span]
                }
                None => {
                    said.extend(named.into_iter().map(|(span, civil)| ((row.id, span.start), civil)));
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
        // A series ended its budget inside this slice: the page ends there, and its cursor names the next instant.
        if cut.is_some() {
            next = cut;
            break;
        }
    }
    found.sort_unstable();
    found.dedup();
    Ok((zone, found, next, rows, said))
}

/// The event as each revision of it that waits for the review would set it. An absence that waits says no time: it
/// holds none, and like every waiting revision it frees none.
fn held_of(call: &Call, event: &EventState) -> Vec<EventState> {
    let waiting = call.view.scan(&crate::kinds::SOURCE_TEXT, &event.id.0.to_stored()).into_iter().filter(|(key, row)| key.ends_with(super::import::WAITING) && row.place.is_inside(&call.cx.place));
    // Only a revision of the event holds time: an absence has no text, and the passport of a push says no time.
    waiting.filter_map(|(_, row)| row.read_in_form::<crate::forms::SourceTextRow>().ok()).filter(|row| row.kept.is_some() && super::import::states_revision(event, row)).map(|row| event.as_waiting(&row.claims, (row.start_utc, row.end_utc))).collect()
}

/// `calendar.busy`: merged spans, no id and no title.
pub(crate) fn busy_in(call: &Call, query: BusyQuery) -> Result<Answer, Refusal> {
    let zone = AnswerZone::new(&query.zone)?;
    let (slices, mut next) = page(query.from_utc, query.to_utc, query.cursor.as_deref())?;
    let selectors = super::event::systems_of(call, &query.accounts)?.into_iter().map(|system| CalendarSel { system: Some(system) }).collect::<Vec<_>>();
    // Old `freebusy.rs`: "a held claim may keep a slot busy and never frees one". Every event is read as written
    // and as each revision that waits would set it, and a slot either read finds busy is busy.
    let events = load_all(call);
    let waiting: Vec<EventState> = events.iter().flat_map(|event| held_of(call, event)).collect();
    // Every interval is cut to the page being answered, so a resumed page repeats nothing of the page before.
    let (page_start, mut page_end) = (slices.first().map_or(query.from_utc, |slice| slice.start), slices.last().map_or(query.to_utc, |slice| slice.end));
    let mut civil: Vec<BusyInterval> = Vec::new();
    let (mut written, mut held) = (Vec::new(), Vec::new());
    for (lane, is_held) in [(&events, false), (&waiting, true)] {
        for event in lane {
            // The calendars the caller named, before any expansion and before any ceiling: a calendar that was
            // not asked for never refuses the answer.
            let Some(row) = event.row().filter(|row| crate::busy::matches_selectors(row.facts.systems(), &selectors)) else { continue };
            // A detached occurrence that vanished from its source is no slot and no mask.
            if masks_nothing(event, &row) {
                continue;
            }
            match civil_in_zone(event, &query.zone) {
                // A lone event in civil time is busy where it falls in the caller's zone.
                Some(span) if row.facts.blocks_time() && !row.facts.is_cancelled() => {
                    let (first, last) = (span.start.max(page_start), span.end.min(page_end));
                    if first <= last {
                        civil.push(BusyInterval { start_utc: first, end_utc: last + 1, source: row.id });
                    }
                }
                Some(_) => {}
                None if is_held => held.push(row),
                None => written.push(row),
            }
        }
    }
    let busy_rows = BusyRows { written, held, ..BusyRows::default() };
    let mut cursors = [SeriesCursors::default(), SeriesCursors::default()];
    let mut intervals = civil;
    for slice in &slices {
        let (slice, cut) = within_budget(busy_rows.written.iter().chain(&busy_rows.held).filter(|row| row.facts.blocks_time() && !row.facts.is_cancelled()), *slice, (query.from_utc, query.to_utc))?;
        intervals.extend(busy_union(&busy_rows, &selectors, slice, None, &mut cursors).map_err(bad_value)?);
        // A series ended its budget inside this slice: the page ends there, and its cursor names the next instant.
        if cut.is_some() {
            (page_end, next) = (slice.end, cut);
            break;
        }
    }
    let spans = normalize_busy(intervals).into_iter().filter(|interval| interval.start_utc <= page_end).map(|interval| Ok(BusySpan { start: zone.instant(interval.start_utc)?, end: zone.instant((interval.end_utc - 1).min(page_end))? })).collect::<Result<Vec<_>, Refusal>>()?;
    done(&Busy { zone: query.zone.clone(), spans, next }, Batch::new())
}
