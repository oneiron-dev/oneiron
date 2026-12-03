// PORTED FROM crates/oneiron/src/booking/solver/oracle.rs, solver/counts.rs, solver/interval.rs (slot_mask) and crates/oneiron/src/booking/constraint.rs (SolveRequest) @ fc850abbb26
//! One solve, in two steps around the spine's reads.
//!
//! [`plan_solve`] settles every rule that needs no read (the visitor zone, the constraint, the row, the length, the
//! bookable extent) and says what to read: busy time over `busy_read_span`, holds over `extent`, confirmed starts
//! over `count_read_span`. The spine reads them through `calendar.busy` and its own rows; [`solve_slots`] runs the
//! eight stages over them. The extent is settled BEFORE the reads, so a caller asking for centuries reads no more
//! than the page's own horizon.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::civil_time::{ZoneRules, local_day, visitor_zone_refusal, week_of};
use crate::constraint::{Constraint, InclusiveUtcWindow, validate_visitor_zone};
use crate::event_type::EventType;
use crate::refusal::BookingRefusal;
use crate::solver_stages::{
    CapFilledDays, CapTallies, apply_buffers, apply_event_type_knobs, attach_busy, bookable_extent, buffer_pad,
    enforce_notice_and_window, rank_and_emit, route_host_masks, subtract_live_holds, working_hours_mask,
};
use crate::span::{Span, half_open_of_inclusive};

/// A visitor-local week starts at most seven days plus the widest zone offset before any instant in it: eight days
/// either side of the extent reads every booking those weeks hold, whatever the zone.
pub const COUNT_SCAN_MARGIN_SECS: u64 = 8 * 86_400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SolveRequest {
    pub event_type: String,
    /// The window asked, inclusive at both ends.
    pub window: InclusiveUtcWindow,
    pub constraint: Option<Constraint>,
    pub visitor_tz: String,
    #[serde(default)]
    pub duration_min: Option<u16>,
}

/// The whole minutes of a slot's length, when it is whole minutes that fit.
#[must_use]
pub fn slot_duration_min(slot: Span) -> Option<u16> {
    let secs = slot.end.checked_sub(slot.start)?;
    if secs % 60 != 0 {
        return None;
    }
    u16::try_from(secs / 60).ok()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RankedSlot {
    pub start_utc: u64,
    pub end_utc: u64,
    pub rank: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookingCapKind {
    Daily,
    Weekly,
}

/// A day of the visitor's wall that a meeting cap filled: the day's number since `1970-01-01` on that wall (the
/// old form said the date as text; the civil date of a day is `calendar`'s to say, BOOK-N1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullDay {
    pub day: i64,
    pub cap: BookingCapKind,
}

/// Which hosts a slot was routed to, and their zones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotHostBinding {
    pub start_utc: u64,
    pub end_utc: u64,
    pub host_refs: Vec<String>,
    pub host_zones: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolveResult {
    pub slots: Vec<RankedSlot>,
    pub flex_used: bool,
    pub host_bindings: Vec<SlotHostBinding>,
    pub full_days: Vec<FullDay>,
}

impl SolveResult {
    #[must_use]
    pub const fn empty() -> Self {
        Self { slots: Vec::new(), flex_used: false, host_bindings: Vec::new(), full_days: Vec::new() }
    }
}

/// What a visitor is shown of a solve: the event type, the window, the ranked slots, whether the flex pool answered
/// and the days a cap filled. No title, body, attendee, busy span or calendar has a field to travel in (BOOK-I7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlotMask {
    pub event_type: String,
    pub window_start_utc: u64,
    /// Half-open.
    pub window_end_utc: u64,
    pub slots: Vec<RankedSlot>,
    pub flex_used: bool,
    pub full_days: Vec<FullDay>,
}

#[must_use]
pub fn slot_mask(request: &SolveRequest, solved: SolveResult) -> SlotMask {
    SlotMask {
        event_type: request.event_type.clone(),
        window_start_utc: request.window.start,
        window_end_utc: request.window.end.saturating_add(1),
        slots: solved.slots,
        flex_used: solved.flex_used,
        full_days: solved.full_days,
    }
}

/// One period's confirmed bookings, spanning exactly them, so its start falls in the period it is charged to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingCountBucket {
    pub window_start_utc: u64,
    pub window_end_utc: u64,
    pub confirmed: u16,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingCounts {
    pub daily: Vec<BookingCountBucket>,
    pub weekly: Vec<BookingCountBucket>,
}

/// Buckets the starts of the confirmed bookings read over `count_read_span` (a booking being moved is left out by
/// the read) by visitor-local day and week, keeping only the weeks the extent touches: a booking earlier on a
/// candidate's day, or earlier in its week, counts though it lies outside the extent.
///
/// # Errors
/// `InvalidConstraint` when an instant has no visitor-local date.
pub fn count_bookings(starts: &[u64], extent: Span, visitor_tz: &str, zones: &dyn ZoneRules) -> Result<BookingCounts, BookingRefusal> {
    let day_of = |utc: u64| local_day(zones, utc, visitor_tz).map_err(|fault| visitor_zone_refusal(&fault));
    let first_week = week_of(day_of(extent.start)?);
    let last_week = week_of(day_of(extent.end.saturating_sub(1))?);
    let mut daily: BTreeMap<i64, BookingCountBucket> = BTreeMap::new();
    let mut weekly: BTreeMap<i64, BookingCountBucket> = BTreeMap::new();
    for start in starts.iter().copied() {
        let day = day_of(start)?;
        let week = week_of(day);
        if week < first_week || week > last_week {
            continue;
        }
        charge(daily.entry(day).or_insert_with(|| fresh_bucket(start)), start);
        charge(weekly.entry(week).or_insert_with(|| fresh_bucket(start)), start);
    }
    Ok(BookingCounts { daily: daily.into_values().collect(), weekly: weekly.into_values().collect() })
}

const fn fresh_bucket(start: u64) -> BookingCountBucket {
    BookingCountBucket { window_start_utc: start, window_end_utc: start.saturating_add(1), confirmed: 0 }
}

fn charge(bucket: &mut BookingCountBucket, start: u64) {
    bucket.window_start_utc = bucket.window_start_utc.min(start);
    bucket.window_end_utc = bucket.window_end_utc.max(start.saturating_add(1));
    bucket.confirmed = bucket.confirmed.saturating_add(1);
}

/// Whether a meeting cap binds this solve, or is lifted (to show what lies past a full day).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeetingCaps {
    Bind,
    Lift,
}

/// A solve whose rules are settled and whose reads are named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolvePlan {
    /// The row as solved: the owner's notice rule applied, the length asked, caps lifted when asked.
    pub event_type: EventType,
    /// The bookable extent; read live holds over it.
    pub extent: Span,
    /// Read each host's busy time over it: the extent padded by the buffers, since a busy span just outside still
    /// casts its buffer inside.
    pub busy_read_span: Span,
    /// Read confirmed starts over it; `None` when no cap binds, and then nothing is counted.
    pub count_read_span: Option<Span>,
}

/// Settles a solve's rules in the old order. `notice_override` is the owner's active notice rule (FIX 9630);
/// `max_lengths` the Setting `booking.event_type.max_lengths`. `Ok(None)` answers no slot and needs no read.
///
/// # Errors
/// `InvalidConstraint` for the visitor's zone, constraint or window; `InvalidConfig` for the row.
pub fn plan_solve(
    event_type: &EventType,
    request: &SolveRequest,
    now_utc: u64,
    notice_override: Option<u64>,
    caps: MeetingCaps,
    max_lengths: usize,
    zones: &dyn ZoneRules,
) -> Result<Option<SolvePlan>, BookingRefusal> {
    // The visitor zone is checked, never guessed: a bad one fails here rather than falling back to UTC.
    validate_visitor_zone(&request.visitor_tz)?;
    zones.utc_to_wall(now_utc, &request.visitor_tz).map_err(|fault| visitor_zone_refusal(&fault))?;
    if let Some(constraint) = &request.constraint {
        constraint.validate()?;
    }
    let requested = half_open_of_inclusive(request.window.start, request.window.end)?;
    let mut solved = event_type.clone();
    if let Some(notice) = notice_override {
        solved.min_notice_secs = notice;
    }
    solved.validate(max_lengths)?;
    if solved.key != request.event_type {
        return Err(BookingRefusal::InvalidConfig(format!(
            "configuration is for event type {}, not {}",
            solved.key, request.event_type
        )));
    }
    if caps == MeetingCaps::Lift {
        solved.daily_cap = None;
        solved.weekly_cap = None;
    }
    // A length the row does not offer has no slot, never a fall back to the default.
    let Some(duration_min) = solved.offered_duration_min(request.duration_min) else {
        return Ok(None);
    };
    solved.duration_min = duration_min;
    let Some(extent) = bookable_extent(requested, now_utc, &solved) else {
        return Ok(None);
    };
    let pad = buffer_pad(&solved);
    let busy_read_span = Span { start: extent.start.saturating_sub(pad), end: extent.end.saturating_add(pad) };
    let count_read_span = (solved.daily_cap.is_some() || solved.weekly_cap.is_some()).then(|| Span {
        start: extent.start.saturating_sub(COUNT_SCAN_MARGIN_SECS),
        end: extent.end.saturating_sub(1).saturating_add(COUNT_SCAN_MARGIN_SECS).saturating_add(1),
    });
    Ok(Some(SolvePlan { event_type: solved, extent, busy_read_span, count_read_span }))
}

/// Runs the eight stages over what the plan named, then, when the visitor allows it, over the flex pool: after the
/// ordinary hours offer nothing, or beside them when the row says `flex_with_ordinary`.
///
/// # Errors
/// `InvalidConfig` for a host zone or a host with no busy read.
pub fn solve_slots(
    plan: &SolvePlan,
    request: &SolveRequest,
    now_utc: u64,
    busy_by_host: &[(String, Vec<Span>)],
    counts: &BookingCounts,
    holds: &[Span],
    zones: &dyn ZoneRules,
) -> Result<SolveResult, BookingRefusal> {
    let tallies = CapTallies::of(counts, &request.visitor_tz, zones);
    let run = |event_type: &EventType| -> Result<SolveResult, BookingRefusal> {
        let hours = working_hours_mask(event_type, plan.extent, zones)?;
        let attached = attach_busy(hours, busy_by_host)?;
        let buffered = apply_buffers(attached, event_type);
        let noticed = enforce_notice_and_window(buffered, now_utc, plan.extent, event_type);
        let mut filled = CapFilledDays::new();
        let knobbed = apply_event_type_knobs(noticed, event_type, &request.visitor_tz, &tallies, &mut filled, zones);
        let held = subtract_live_holds(knobbed, holds);
        let routed = route_host_masks(held, event_type.routing);
        Ok(rank_and_emit(routed, event_type, request.constraint.as_ref(), &request.visitor_tz, &tallies, filled, zones))
    };
    let solved = &plan.event_type;
    let primary = run(solved)?;
    let flex_allowed = request.constraint.as_ref().is_none_or(|constraint| constraint.allow_flex_pool);
    if solved.flex_windows.is_empty() || !flex_allowed || (!primary.slots.is_empty() && !solved.flex_with_ordinary) {
        return Ok(primary);
    }
    // The whole pipeline again over the widened row keeps every stage a function of one row.
    let mut widened_row = solved.clone();
    for host in &mut widened_row.hosts {
        host.working_hours.extend(solved.flex_windows.iter().copied());
    }
    let mut widened = run(&widened_row)?;
    let ordinary: BTreeSet<(u64, u64)> = primary.slots.iter().map(|slot| (slot.start_utc, slot.end_utc)).collect();
    widened.flex_used = widened.slots.iter().any(|slot| !ordinary.contains(&(slot.start_utc, slot.end_utc)));
    Ok(widened)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::civil_time::test_zones::TestZones;
    use crate::constraint::{CONSTRAINT_SCHEMA_VERSION, ConstraintWeekday, LocalMinuteWindow};
    use crate::event_type::tests::{event_type, every_day, host};
    use crate::event_type::{DEFAULT_MAX_LENGTHS, WeeklyWallWindow};

    const DAY: u64 = 86_400;
    /// 2026-03-02, a Monday, 00:00 UTC.
    const MONDAY: u64 = 20_514 * DAY;

    fn request(start: u64, end_inclusive: u64) -> SolveRequest {
        SolveRequest {
            event_type: "intro".to_owned(),
            window: InclusiveUtcWindow { start, end: end_inclusive },
            constraint: None,
            visitor_tz: "UTC".to_owned(),
            duration_min: None,
        }
    }

    /// Plans, reads nothing but what is handed in, and solves.
    fn solve(row: &EventType, request: &SolveRequest, now: u64, busy: &[(String, Vec<Span>)], starts: &[u64], holds: &[Span]) -> SolveResult {
        let Some(plan) = plan_solve(row, request, now, None, MeetingCaps::Bind, DEFAULT_MAX_LENGTHS, &TestZones).unwrap() else {
            return SolveResult::empty();
        };
        let counts = match plan.count_read_span {
            Some(span) => {
                let read: Vec<u64> = starts.iter().copied().filter(|start| span.start <= *start && *start < span.end).collect();
                count_bookings(&read, plan.extent, &request.visitor_tz, &TestZones).unwrap()
            }
            None => BookingCounts::default(),
        };
        solve_slots(&plan, request, now, busy, &counts, holds, &TestZones).unwrap()
    }

    fn starts(result: &SolveResult) -> Vec<u64> {
        let mut starts: Vec<u64> = result.slots.iter().map(|slot| slot.start_utc).collect();
        starts.sort_unstable();
        starts
    }

    fn nine_to_eleven() -> EventType {
        event_type(vec![host("host-a", "UTC", every_day(540, 660))])
    }

    #[test]
    fn slots_follow_working_hours_and_offer_no_time_the_host_is_busy() {
        let row = nine_to_eleven();
        let busy = vec![("host-a".to_owned(), vec![Span::new(MONDAY + 9 * 3_600 + 1_800, MONDAY + 10 * 3_600)])];
        let result = solve(&row, &request(MONDAY, MONDAY + DAY - 1), MONDAY - DAY, &busy, &[], &[]);
        let nine = MONDAY + 9 * 3_600;
        assert_eq!(starts(&result), vec![nine, nine + 3_600, nine + 5_400]);
        assert!(result.slots.iter().all(|slot| slot.end_utc <= MONDAY + 11 * 3_600));
        assert_eq!(result.host_bindings[0].host_zones, vec!["UTC".to_owned()]);
    }

    #[test]
    fn buffers_keep_the_gap_either_side_of_a_busy_span_also_from_outside_the_extent() {
        let mut row = nine_to_eleven();
        row.pre_buffer_min = 15;
        row.post_buffer_min = 15;
        let nine = MONDAY + 9 * 3_600;
        // Busy until 09:00, before the extent starts at 09:00: its buffer still reaches 09:30.
        let busy = vec![("host-a".to_owned(), vec![Span::new(nine - 1_800, nine)])];
        let plan = plan_solve(&row, &request(nine, MONDAY + DAY - 1), MONDAY - DAY, None, MeetingCaps::Bind, 8, &TestZones)
            .unwrap()
            .unwrap();
        assert_eq!(plan.busy_read_span.start, nine - 1_800);
        let result = solve(&row, &request(nine, MONDAY + DAY - 1), MONDAY - DAY, &busy, &[], &[]);
        assert_eq!(starts(&result), vec![nine + 1_800, nine + 3_600, nine + 5_400]);
    }

    #[test]
    fn notice_and_horizon_clip_and_a_window_of_centuries_reads_only_the_horizon() {
        let mut row = nine_to_eleven();
        row.min_notice_secs = DAY;
        row.booking_window_secs = 2 * DAY;
        let now = MONDAY;
        let plan = plan_solve(&row, &request(0, u64::MAX - 1), now, None, MeetingCaps::Bind, 8, &TestZones).unwrap().unwrap();
        assert_eq!(plan.extent, Span::new(now + DAY, now + 2 * DAY));
        let result = solve(&row, &request(0, u64::MAX - 1), now, &[("host-a".to_owned(), vec![])], &[], &[]);
        assert!(result.slots.iter().all(|slot| slot.start_utc >= now + DAY && slot.end_utc <= now + 2 * DAY));
        assert_eq!(result.slots.len(), 4);
        // Nothing bookable: no plan, no read.
        assert_eq!(plan_solve(&row, &request(0, now), now, None, MeetingCaps::Bind, 8, &TestZones), Ok(None));
    }

    #[test]
    fn the_owners_notice_rule_replaces_the_rows_notice() {
        let row = nine_to_eleven();
        let plan = plan_solve(&row, &request(MONDAY, MONDAY + DAY - 1), MONDAY - DAY, Some(DAY + 10 * 3_600), MeetingCaps::Bind, 8, &TestZones)
            .unwrap()
            .unwrap();
        assert_eq!(plan.extent.start, MONDAY + 10 * 3_600);
    }

    #[test]
    fn a_daily_cap_empties_the_visitors_day_and_names_it() {
        let mut row = nine_to_eleven();
        row.daily_cap = Some(1);
        let booked = MONDAY + 9 * 3_600;
        let result = solve(&row, &request(MONDAY, MONDAY + 2 * DAY - 1), MONDAY - DAY, &[("host-a".to_owned(), vec![])], &[booked], &[]);
        assert!(result.slots.iter().all(|slot| slot.start_utc >= MONDAY + DAY));
        assert_eq!(result.full_days, vec![FullDay { day: 20_514, cap: BookingCapKind::Daily }]);
        // Lifted, the same day is offered.
        let plan = plan_solve(&row, &request(MONDAY, MONDAY + 2 * DAY - 1), MONDAY - DAY, None, MeetingCaps::Lift, 8, &TestZones).unwrap().unwrap();
        assert_eq!(plan.count_read_span, None);
    }

    #[test]
    fn a_weekly_cap_counts_a_booking_earlier_in_the_week_outside_the_extent() {
        let mut row = nine_to_eleven();
        row.weekly_cap = Some(1);
        let monday_booking = MONDAY + 9 * 3_600;
        let wednesday = MONDAY + 2 * DAY;
        let result = solve(&row, &request(wednesday, wednesday + DAY - 1), MONDAY - DAY, &[("host-a".to_owned(), vec![])], &[monday_booking], &[]);
        assert!(result.slots.is_empty());
        assert_eq!(result.full_days[0].cap, BookingCapKind::Weekly);
    }

    #[test]
    fn a_live_hold_takes_the_slots_it_touches_from_every_host() {
        let row = nine_to_eleven();
        let nine = MONDAY + 9 * 3_600;
        let result = solve(&row, &request(MONDAY, MONDAY + DAY - 1), MONDAY - DAY, &[("host-a".to_owned(), vec![])], &[], &[Span::new(nine + 60, nine + 120)]);
        assert_eq!(starts(&result), vec![nine + 1_800, nine + 3_600, nine + 5_400]);
    }

    #[test]
    fn both_routing_offers_only_the_time_every_host_shares_on_one_grid() {
        let mut row = event_type(vec![host("host-a", "UTC", every_day(540, 660)), host("host-b", "Test/Plus9", every_day(1_080, 1_170))]);
        row.routing = crate::event_type::RoutingMode::Both;
        // host-b's 18:00 to 19:30 at +9 is 09:00 to 10:30 UTC.
        let busy = vec![("host-a".to_owned(), vec![]), ("host-b".to_owned(), vec![])];
        let result = solve(&row, &request(MONDAY, MONDAY + DAY - 1), MONDAY - DAY, &busy, &[], &[]);
        let nine = MONDAY + 9 * 3_600;
        assert_eq!(starts(&result), vec![nine, nine + 1_800, nine + 3_600]);
        assert_eq!(result.host_bindings[0].host_zones, vec!["UTC".to_owned(), "Test/Plus9".to_owned()]);
    }

    #[test]
    fn a_host_with_no_busy_read_is_a_wiring_fault_not_a_free_host() {
        let row = nine_to_eleven();
        let request = request(MONDAY, MONDAY + DAY - 1);
        let plan = plan_solve(&row, &request, MONDAY - DAY, None, MeetingCaps::Bind, 8, &TestZones).unwrap().unwrap();
        assert!(matches!(
            solve_slots(&plan, &request, MONDAY - DAY, &[], &BookingCounts::default(), &[], &TestZones),
            Err(BookingRefusal::InvalidConfig(_))
        ));
    }

    #[test]
    fn the_constraint_filters_by_weekday_local_minute_and_utc_window_and_preferred_hours_rank_first() {
        let mut row = event_type(vec![host("host-a", "UTC", every_day(540, 660))]);
        row.hosts[0].preferred_hours = vec![WeeklyWallWindow { weekday: 0, start_minute: 600, end_minute: 660 }];
        let mut asked = request(MONDAY, MONDAY + 2 * DAY - 1);
        asked.constraint = Some(Constraint {
            schema_version: CONSTRAINT_SCHEMA_VERSION,
            weekdays: vec![ConstraintWeekday::Monday],
            local_time_windows: vec![LocalMinuteWindow { start_minute: 570, end_minute: 660 }],
            utc_window: None,
            allow_flex_pool: false,
        });
        let result = solve(&row, &asked, MONDAY - DAY, &[("host-a".to_owned(), vec![])], &[], &[]);
        let nine = MONDAY + 9 * 3_600;
        let order: Vec<u64> = result.slots.iter().map(|slot| slot.start_utc).collect();
        assert_eq!(order, vec![nine + 3_600, nine + 5_400, nine + 1_800]);
        assert_eq!(result.slots[0].rank, crate::solver_stages::PREFERRED_RANK);
    }

    #[test]
    fn the_flex_pool_answers_only_when_ordinary_hours_offer_nothing_and_the_visitor_allows_it() {
        let mut row = event_type(vec![host("host-a", "UTC", every_day(540, 600))]);
        row.flex_windows = every_day(1_080, 1_140);
        let busy_all_morning = vec![("host-a".to_owned(), vec![Span::new(MONDAY, MONDAY + 12 * 3_600)])];
        let result = solve(&row, &request(MONDAY, MONDAY + DAY - 1), MONDAY - DAY, &busy_all_morning, &[], &[]);
        assert!(result.flex_used);
        assert_eq!(starts(&result), vec![MONDAY + 18 * 3_600, MONDAY + 18 * 3_600 + 1_800]);
        // Ordinary hours free: no flex.
        let free = solve(&row, &request(MONDAY, MONDAY + DAY - 1), MONDAY - DAY, &[("host-a".to_owned(), vec![])], &[], &[]);
        assert!(!free.flex_used);
        assert_eq!(free.slots.len(), 2);
        // The visitor did not allow it.
        let mut no_flex = request(MONDAY, MONDAY + DAY - 1);
        no_flex.constraint = Some(Constraint { schema_version: 1, weekdays: vec![], local_time_windows: vec![], utc_window: None, allow_flex_pool: false });
        assert!(solve(&row, &no_flex, MONDAY - DAY, &busy_all_morning, &[], &[]).slots.is_empty());
    }

    #[test]
    fn a_length_the_row_does_not_offer_answers_no_slot() {
        let row = nine_to_eleven();
        let mut asked = request(MONDAY, MONDAY + DAY - 1);
        asked.duration_min = Some(45);
        assert_eq!(plan_solve(&row, &asked, MONDAY - DAY, None, MeetingCaps::Bind, 8, &TestZones), Ok(None));
    }

    #[test]
    fn a_bad_visitor_zone_or_another_rows_key_is_refused_before_any_read() {
        let row = nine_to_eleven();
        let mut asked = request(MONDAY, MONDAY + DAY - 1);
        asked.visitor_tz = "Nowhere/Else".to_owned();
        assert!(matches!(plan_solve(&row, &asked, MONDAY, None, MeetingCaps::Bind, 8, &TestZones), Err(BookingRefusal::InvalidConstraint(_))));
        let mut other = request(MONDAY, MONDAY + DAY - 1);
        other.event_type = "other".to_owned();
        assert!(matches!(plan_solve(&row, &other, MONDAY, None, MeetingCaps::Bind, 8, &TestZones), Err(BookingRefusal::InvalidConfig(_))));
    }

    #[test]
    fn the_visitors_mask_carries_the_half_open_window_and_the_ranked_slots_only() {
        let asked = request(MONDAY, MONDAY + DAY - 1);
        let mask = slot_mask(&asked, SolveResult::empty());
        assert_eq!((mask.window_start_utc, mask.window_end_utc), (MONDAY, MONDAY + DAY));
        assert_eq!(slot_duration_min(Span::new(0, 1_800)), Some(30));
        assert_eq!(slot_duration_min(Span::new(0, 1_801)), None);
    }

    #[test]
    fn a_spring_forward_gap_skips_that_days_window() {
        let row = event_type(vec![host("host-a", "Test/Gap", every_day(120, 240))]);
        let gap_day = crate::civil_time::test_zones::GAP_DAY as u64 * DAY;
        let result = solve(&row, &request(gap_day - DAY, gap_day + 2 * DAY - 1), gap_day - 2 * DAY, &[("host-a".to_owned(), vec![])], &[], &[]);
        assert!(result.slots.iter().all(|slot| !(gap_day..gap_day + DAY).contains(&slot.start_utc)));
        assert!(!result.slots.is_empty());
    }
}
