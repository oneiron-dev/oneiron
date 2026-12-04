//! What the old reader (crates/oneiron-contracts/src/temporal.rs) got wrong at the edges of the calendar and the
//! zones, the phrase ceiling, and properties of the spans over any text.

use proptest::prelude::*;

use super::TemporalHintStatus::{Unresolved, Used};
use super::{
    OpenPhrase, TemporalExpression, WeekdayRelation, TEMPORAL_MAX_PHRASES, TemporalReference, TemporalRefusal, TimeRange,
    parse_temporal_expression, temporal_hints_from_query, temporal_phrase_spans,
    temporal_phrase_steps,
};
use crate::grammar::temporal_tokens;

const FROZEN_NOW: u64 = 1_710_504_000; // 2024-03-15T12:00:00Z, a Friday
const UTC: TemporalReference = TemporalReference::utc(FROZEN_NOW);

fn range(start: u64, end: u64) -> TimeRange {
    TimeRange { start, end }
}

/// The old reader clamped a calendar range wholly before 1970 to the one second `0..=0` and used it: `60 years ago`
/// read beside `yesterday` widened the query's window to start at 1970. Now it is refused by name and the hint is
/// unresolved; a range that only starts before 1970 keeps its part after.
#[test]
fn a_range_wholly_before_1970_is_refused_not_read_as_the_epoch() {
    for phrase in ["60 years ago", "10,000 weeks ago", "300 quarters ago"] {
        assert_eq!(
            parse_temporal_expression(phrase, UTC),
            Err(TemporalRefusal::BeforeEpoch),
            "{phrase}"
        );
    }
    // 10,000 days (the count's ceiling) before 2024-03-15 is 1996: read as before.
    assert!(parse_temporal_expression("ten thousand days ago", UTC).is_ok());
    let read = temporal_hints_from_query("decided 60 years ago, shipped yesterday", UTC).unwrap();
    assert_eq!(
        read.hints
            .iter()
            .map(|hint| (hint.phrase.as_str(), hint.status, hint.start))
            .collect::<Vec<_>>(),
        [
            ("60 years ago", Unresolved, None),
            ("yesterday", Used, Some(1_710_374_400))
        ]
    );
    assert_eq!(read.range, Some(range(1_710_374_400, 1_710_460_799)));
    // The week of Monday 1969-12-29 holds 1970-01-01 to 04: its part after 1970 stays.
    assert_eq!(
        parse_temporal_expression("2828 weeks ago", UTC),
        Ok(range(0, 4 * 86_400 - 1))
    );
}

/// At 2024-03-31T20:00Z it is already 1 April at UTC+9: `last month` is the reader's March and `this month` the
/// reader's April, each from the zone's midnight. The old reader, in UTC, gave February and March.
#[test]
fn last_month_at_a_zones_month_edge_is_the_readers_month() {
    let now = 1_711_915_200;
    let tokyo = TemporalReference {
        now,
        utc_offset_secs: 9 * 3_600,
        week_start: 0,
    };
    assert_eq!(
        parse_temporal_expression("last month", tokyo),
        Ok(range(1_709_218_800, 1_711_897_199))
    );
    assert_eq!(
        parse_temporal_expression("this month", tokyo),
        Ok(range(1_711_897_200, 1_714_489_199))
    );
    assert_eq!(
        parse_temporal_expression("this month", TemporalReference::utc(now)),
        Ok(range(1_709_251_200, 1_711_929_599))
    );
}

/// One moment names two days: 2024-03-15T02:00Z is Friday in UTC and Thursday 21:00 at UTC-5. There `next friday`
/// is the reader's tomorrow, not the Friday a week on that the old reader gave.
#[test]
fn a_weekday_west_of_utc_names_the_readers_day() {
    let now = 1_710_468_000;
    let west = TemporalReference {
        now,
        utc_offset_secs: -5 * 3_600,
        week_start: 0,
    };
    let friday = range(1_710_478_800, 1_710_565_199);
    assert_eq!(parse_temporal_expression("next friday", west), Ok(friday));
    assert_eq!(parse_temporal_expression("this friday", west), Ok(friday));
    assert_eq!(
        parse_temporal_expression("today", west),
        Ok(range(1_710_392_400, 1_710_478_799))
    );
    assert_eq!(
        parse_temporal_expression("next friday", TemporalReference::utc(now)),
        Ok(range(1_711_065_600, 1_711_151_999))
    );
}

/// On the last day of a month, a month back is the whole calendar month before (29 days in February 2024), never
/// a count of 30 days that lands inside it.
#[test]
fn a_month_ago_on_the_thirty_first_is_the_whole_month_before() {
    let end_of_march = TemporalReference::utc(1_711_886_400); // 2024-03-31T12:00Z
    let february = range(1_706_745_600, 1_709_251_199);
    assert_eq!(parse_temporal_expression("a month ago", end_of_march), Ok(february));
    assert_eq!(parse_temporal_expression("last month", end_of_march), Ok(february));
    assert_eq!(
        parse_temporal_expression("next month", end_of_march),
        Ok(range(1_711_929_600, 1_714_521_599))
    );
}

/// A weekday a caller builds by hand past Sunday is refused, not read as another day.
#[test]
fn a_weekday_past_sunday_built_by_hand_is_refused() {
    let built = TemporalExpression::Weekday {
        weekday: 9,
        relation: WeekdayRelation::Next,
    };
    assert!(matches!(
        built.resolve(UTC),
        Err(TemporalRefusal::Unsupported { .. })
    ));
}

/// The whole-text readers report at most `TEMPORAL_MAX_PHRASES`; past it they refuse by name, and the step reader,
/// the door for reading in parts, still reads the text.
#[test]
fn more_phrases_than_the_ceiling_are_refused_by_name() {
    let full = "today ".repeat(TEMPORAL_MAX_PHRASES);
    assert_eq!(temporal_phrase_spans(&full).unwrap().len(), TEMPORAL_MAX_PHRASES);
    assert_eq!(
        temporal_hints_from_query(&full, UTC).unwrap().hints.len(),
        TEMPORAL_MAX_PHRASES
    );
    let over = full + "today";
    assert_eq!(temporal_phrase_spans(&over), Err(TemporalRefusal::TooManyPhrases));
    assert_eq!(
        temporal_hints_from_query(&over, UTC),
        Err(TemporalRefusal::TooManyPhrases)
    );
    let steps = temporal_phrase_steps(&over, 0, 64, OpenPhrase::default(), true).unwrap();
    assert_eq!(
        steps.iter().filter(|step| step.phrase.is_some()).count(),
        TEMPORAL_MAX_PHRASES + 1
    );
}

/// The words the reader's grammar knows, glued to arbitrary text (any script, punctuation, digits).
fn any_text() -> impl Strategy<Value = String> {
    let words = [
        "last", "past", "this", "next", "a", "an", "half", "of", "few", "couple", "several", "two",
        "hundred", "and", "3", "1,000", ".5", "0.5", "days", "week", "month", "years", "ago",
        "friday", "night", "today", "Tomorrow", "YESTERDAY", "recent",
    ];
    let piece = prop_oneof![
        3 => prop::sample::select(words.to_vec()).prop_map(str::to_owned),
        1 => "\\PC{0,4}",
    ];
    let gap = prop::sample::select(vec![" ", "", ", ", ".", "-", "\u{e9}", "  "]);
    prop::collection::vec((piece, gap), 0..32).prop_map(|parts| {
        parts
            .into_iter()
            .map(|(piece, gap)| piece + gap)
            .collect()
    })
}

/// The words of `text` as the reader tokenizes it, cut out of any context.
fn words_of(text: &str) -> String {
    temporal_tokens(text).0.join(" ")
}

/// Found by the property below: a `.` after a letter is no decimal point, so `last.5 days` is `last 5 days`.
#[test]
fn a_point_after_a_letter_opens_no_decimal() {
    let read = temporal_hints_from_query("last.5 days", UTC).unwrap();
    assert_eq!(read.hints[0].phrase, "last 5 days");
    assert_eq!(read.hints[0].status, Used);
}

proptest! {
    /// A phrase found lies inside the text, on character boundaries, in reading order and apart from the others;
    /// reading twice gives the same; the query reader reports the same phrases, each the words of its span cut out
    /// of the text (a phrase reads the same without what stands around it: a window's reader may cut there).
    #[test]
    fn spans_lie_inside_the_text_and_read_the_same_twice(text in any_text()) {
        let spans = temporal_phrase_spans(&text).unwrap();
        prop_assert_eq!(&spans, &temporal_phrase_spans(&text).unwrap());
        let mut after = 0;
        for span in &spans {
            prop_assert!(after <= span.start && span.start < span.end && span.end <= text.len());
            prop_assert!(text.is_char_boundary(span.start) && text.is_char_boundary(span.end));
            after = span.end;
        }
        let read = temporal_hints_from_query(&text, UTC).unwrap();
        prop_assert_eq!(&read, &temporal_hints_from_query(&text, UTC).unwrap());
        prop_assert_eq!(read.hints.len(), spans.len());
        for (hint, span) in read.hints.iter().zip(&spans) {
            prop_assert_eq!(&hint.phrase, &words_of(&text[span.start..span.end]));
        }
    }

    /// Every resolved range runs forward, and the window covers every used range and nothing past them.
    #[test]
    fn the_window_covers_every_used_range(text in any_text(), offset in -18i32 * 3_600..=18 * 3_600) {
        let reference = TemporalReference { utc_offset_secs: offset, ..UTC };
        let read = temporal_hints_from_query(&text, reference).unwrap();
        let used: Vec<(u64, u64)> = read.hints.iter()
            .filter(|hint| hint.status == Used)
            .map(|hint| (hint.start.unwrap(), hint.end.unwrap()))
            .collect();
        for hint in &read.hints {
            if let (Some(start), Some(end)) = (hint.start, hint.end) {
                prop_assert!(start <= end, "{}", hint.phrase);
            }
        }
        let window = used.iter().fold(None, |window: Option<(u64, u64)>, &(start, end)| {
            Some(window.map_or((start, end), |(low, high)| (low.min(start), high.max(end))))
        });
        prop_assert_eq!(read.range.map(|range| (range.start, range.end)), window);
    }
}
