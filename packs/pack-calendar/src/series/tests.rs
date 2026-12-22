// PORTED FROM crates/oneiron/src/calendar/series/tests.rs @ fc850abbb26
//! Expansion, masking, and claim round-trip tests.

use super::{SeriesDtStart, TimeRange, expand_window};
use crate::calendar_error::CalendarError;
use crate::tz::{WallTime, utc_to_wall};

/// A made-up entity id for a test (the old `test_util::entity`).
fn entity(tag: u8) -> core_pack_api::rows::memory::EntityId {
    core_pack_api::rows::memory::EntityId::of(&[&[tag]])
}

const LONDON: &str = "Europe/London";
const DAY: u64 = 86_400;

/// `2026-01-05T09:00 Europe/London` — GMT, nowhere near a transition.
const JAN_05_0900_LONDON: u64 = 1_767_603_600;
/// `2026-03-27T01:30 Europe/London` — two days before the gap swallows
/// this wall clock.
const MAR_27_0130_LONDON: u64 = 1_774_575_000;
/// `2026-03-28T01:30 Europe/London`.
const MAR_28_0130_LONDON: u64 = 1_774_661_400;

fn london(dtstart_utc: u64) -> SeriesDtStart<'static> {
    SeriesDtStart {
        dtstart_utc,
        tz: LONDON,
    }
}

fn wall_of(utc: u64) -> WallTime {
    utc_to_wall(utc, LONDON).expect("fixture instant converts")
}

#[test]
fn expand_window_malformed_rule_is_typed_error() {
    for rule in [
        "",
        "this is not a recurrence rule",
        "FREQ=NEVER",
        "FREQ=DAILY;COUNT=every-so-often",
        // RFC 5545 makes INTERVAL and COUNT positive integers. The
        // recurrence engine takes a zero and finishes before producing
        // anything, so these two are precisely the rules that would arrive
        // as a quiet empty calendar rather than as a defect.
        "FREQ=DAILY;INTERVAL=0",
        "FREQ=DAILY;COUNT=0",
        // Ends a day before it starts, which is the same defect written a
        // third way.
        "FREQ=DAILY;UNTIL=20260104T090000Z",
    ] {
        let expanded = expand_window(
            rule,
            london(JAN_05_0900_LONDON),
            TimeRange {
                start: JAN_05_0900_LONDON,
                end: JAN_05_0900_LONDON + DAY,
            },
        );
        assert_eq!(
            expanded,
            Err(CalendarError::InvalidRecurrenceRule {
                rule: rule.to_owned()
            }),
            "{rule:?} must be reported, never answered with an empty series"
        );
    }
}

#[test]
fn expand_window_does_not_report_a_gap_after_the_series_ended() {
    // The window reaches past London's spring-forward gap, but the series
    // stopped a day before it. A gap the series never reaches is not the
    // caller's skip-vs-shift verdict to make, so it ends the walk instead
    // of turning a completed series into an error.
    assert_eq!(
        expand_window(
            "FREQ=DAILY;UNTIL=20260328T013000Z",
            london(MAR_27_0130_LONDON),
            TimeRange {
                start: MAR_27_0130_LONDON,
                end: MAR_27_0130_LONDON + 3 * DAY,
            },
        ),
        Ok(vec![MAR_27_0130_LONDON, MAR_28_0130_LONDON])
    );
}

/// A start in UTC: the walked rules step hourly and by the minute, which a London spring gap refuses.
fn in_utc(dtstart_utc: u64) -> SeriesDtStart<'static> {
    SeriesDtStart { dtstart_utc, tz: "UTC" }
}

/// Rules the paged and carried walks are checked on: dense, counted, and counted with two starts a period.
const WALKED_RULES: [&str; 3] = ["FREQ=MINUTELY;INTERVAL=7", "FREQ=HOURLY;COUNT=3000", "FREQ=HOURLY;BYMINUTE=0,30;COUNT=5000"];

#[test]
fn fix_11998_and_12169_pages_name_exactly_the_starts_of_the_whole_window() {
    use super::expand_window_page;
    let window = TimeRange { start: JAN_05_0900_LONDON, end: JAN_05_0900_LONDON + 120 * DAY };
    for rule in WALKED_RULES {
        let whole = expand_window(rule, in_utc(JAN_05_0900_LONDON), window).expect("whole window expands");
        let (mut paged, mut resume, mut pages) = (Vec::new(), None, 0);
        loop {
            let page = expand_window_page(rule, in_utc(JAN_05_0900_LONDON), window, resume, 1).expect("page expands");
            assert!(!page.starts.is_empty() || page.resume.is_none(), "{rule}: every page moves the walk on");
            paged.extend(page.starts);
            pages += 1;
            resume = page.resume;
            if resume.is_none() {
                break;
            }
        }
        assert!(pages > 1, "{rule}: the budget ended at least one page");
        assert_eq!(paged, whole, "{rule}: the pages name the whole window's starts, no more and no fewer");
    }
}

#[test]
fn fix_16174_consecutive_windows_carried_equal_the_whole_window() {
    use super::expand_window_carried;
    let start = JAN_05_0900_LONDON;
    let whole_window = TimeRange { start, end: start + 160 * DAY - 1 };
    for rule in WALKED_RULES {
        let whole = expand_window(rule, in_utc(start), whole_window).expect("whole window expands");
        let (mut carried, mut cursor) = (Vec::new(), None);
        for part in 0..4 {
            let window = TimeRange { start: start + part * 40 * DAY, end: start + (part + 1) * 40 * DAY - 1 };
            let (starts, next) =
                expand_window_carried(rule, in_utc(start), window, cursor, Some(window.end + 1)).expect("window expands");
            assert_eq!(starts, expand_window(rule, in_utc(start), window).expect("window expands alone"), "{rule}");
            carried.extend(starts);
            cursor = next;
        }
        assert_eq!(carried, whole, "{rule}: the carried windows name the whole span's starts");
    }
}

#[test]
fn fix_16568_civil_rule_reads_until_on_the_utc_carrier_and_drops_hours_of_all_day() {
    use super::{civil_rule, civil_start_key};
    assert_eq!(civil_rule("FREQ=DAILY;UNTIL=20260110;BYHOUR=9", true), "FREQ=DAILY;UNTIL=20260110T000000Z");
    assert_eq!(civil_rule("RRULE:FREQ=WEEKLY;UNTIL=20260110T090000", false), "RRULE:FREQ=WEEKLY;UNTIL=20260110T090000Z");
    assert_eq!(civil_rule("FREQ=DAILY;UNTIL=20260110T090000Z;BYHOUR=9", false), "FREQ=DAILY;UNTIL=20260110T090000Z;BYHOUR=9");
    let wall = crate::claim_values::CalendarWallTimeValue { y: 1970, mo: 1, d: 2, h: 0, mi: 0, s: 0 };
    assert_eq!(civil_start_key(wall), Some(DAY));
    assert_eq!(civil_start_key(crate::claim_values::CalendarWallTimeValue { d: 31, mo: 2, ..wall }), None);
}
