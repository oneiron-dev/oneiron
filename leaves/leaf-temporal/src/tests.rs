// PORTED FROM crates/oneiron-contracts/src/temporal.rs @ fc850abbb26
//! The old file's cases (lines 1033 to 1323), then the promises of the values the old reader took from the clock.

use proptest::prelude::*;

use super::TemporalHintStatus::{Unresolved, Used};
use super::{
    OpenPhrase, QueryTemporalHints, TEMPORAL_MAX_PHRASE_BYTES, TEMPORAL_MAX_REFERENCE_SECS,
    TEMPORAL_MAX_TEXT_BYTES, TemporalReference, TemporalRefusal, TimeRange,
    parse_temporal_expression, temporal_hints_from_query, temporal_phrase_spans,
    temporal_phrase_steps,
};

const FROZEN_NOW: u64 = 1_710_504_000; // 2024-03-15T12:00:00Z, a Friday
const UTC: TemporalReference = TemporalReference::utc(FROZEN_NOW);

fn hints(query: &str) -> QueryTemporalHints {
    temporal_hints_from_query(query, UTC).expect("a short query is read")
}

#[test]
fn query_hints_ignore_words_that_only_look_temporal() {
    for query in [
        "last commit",
        "my last note",
        "last update",
        "show me last",
        "next steps",
        "last 2 commits",
        "this second attempt",
        "last minute changes",
        "a week of notes",
    ] {
        assert_eq!(hints(query), QueryTemporalHints::default(), "{query}");
    }
}

#[test]
fn query_hints_skip_what_they_cannot_resolve_and_cover_the_rest() {
    for (query, phrase) in [
        ("notes from the last several weeks", "last several weeks"),
        ("the agreement from half a year ago", "half a year ago"),
        (
            "the agreement from half of a year ago",
            "half of a year ago",
        ),
        ("the deployment from 0.5 days ago", "0.5 days ago"),
        ("the deployment from .5 days ago", ".5 days ago"),
    ] {
        let read = hints(query);
        assert_eq!(read.range, None, "{query}");
        assert_eq!(read.hints.len(), 1, "{query}");
        assert_eq!(read.hints[0].phrase, phrase);
        assert_eq!(read.hints[0].status, Unresolved);
    }
    let read = hints("recent notes from yesterday");
    let phrases: Vec<_> = read
        .hints
        .iter()
        .map(|hint| (hint.phrase.as_str(), hint.status))
        .collect();
    assert_eq!(phrases, [("recent", Used), ("yesterday", Used)]);
    assert_eq!(
        read.range,
        Some(TimeRange {
            start: 1_709_899_200,
            end: FROZEN_NOW
        })
    );
    let read = hints("rollout tomorrow, decided yesterday");
    assert_eq!(
        read.range,
        Some(TimeRange {
            start: 1_710_374_400,
            end: 1_710_460_799
        })
    );
}

#[test]
fn query_hints_past_the_calendar_resolve_nothing() {
    let read = temporal_hints_from_query("notes from last month", TemporalReference::utc(u64::MAX))
        .unwrap();
    assert_eq!(read.range, None);
    assert_eq!(read.hints[0].status, Unresolved);
}

/// F30 (H56): the direct door refuses a reference moment past year 9999 with a typed refusal for every expression
/// kind; it never panics in calendar conversion.
#[test]
fn direct_resolve_refuses_an_out_of_range_reference_time_f30() {
    for expression in [
        "recent",
        "yesterday",
        "last week",
        "last month",
        "last year",
        "this month",
        "last friday",
        "last 2 weeks",
        "next 3 hours",
    ] {
        for now in [u64::MAX, TEMPORAL_MAX_REFERENCE_SECS + 1] {
            let refused = parse_temporal_expression(expression, TemporalReference::utc(now));
            assert_eq!(
                refused,
                Err(TemporalRefusal::ReferenceOutOfRange),
                "{expression}"
            );
        }
        let last = TemporalReference::utc(TEMPORAL_MAX_REFERENCE_SECS);
        assert!(
            parse_temporal_expression(expression, last).is_ok(),
            "{expression} at the last supported second"
        );
    }
}

#[test]
fn standalone_expression_is_one_resolvable_phrase() {
    let range = parse_temporal_expression("last 2 weeks", UTC).unwrap();
    assert_eq!(
        range,
        TimeRange {
            start: 1_709_294_400,
            end: FROZEN_NOW
        }
    );
    for expression in ["last several weeks", "yesterday at noon", "next steps"] {
        let refused = parse_temporal_expression(expression, UTC);
        assert!(
            matches!(refused, Err(TemporalRefusal::Unsupported { .. })),
            "{expression}"
        );
    }
    assert_eq!(
        parse_temporal_expression(" ", UTC),
        Err(TemporalRefusal::Empty)
    );
}

#[test]
fn a_phrase_or_a_text_over_its_ceiling_is_refused_by_name() {
    let phrase = format!("last {} weeks", "1".repeat(TEMPORAL_MAX_PHRASE_BYTES));
    assert_eq!(
        parse_temporal_expression(&phrase, UTC),
        Err(TemporalRefusal::PhraseTooLong)
    );
    let text = "a".repeat(TEMPORAL_MAX_TEXT_BYTES + 1);
    assert_eq!(
        temporal_hints_from_query(&text, UTC),
        Err(TemporalRefusal::TextTooLong)
    );
    assert_eq!(
        temporal_phrase_spans(&text),
        Err(TemporalRefusal::TextTooLong)
    );
}

/// A count of number words as long as the ceiling allows reads in one pass: it clamps and never restarts inside.
#[test]
fn a_long_run_of_number_words_reads_once_and_clamps() {
    let text = format!(
        "{}days ago",
        "one hundred and one ".repeat(TEMPORAL_MAX_TEXT_BYTES / 24)
    );
    let read = temporal_hints_from_query(&text, UTC).unwrap();
    let clamped = parse_temporal_expression("ten thousand days ago", UTC).unwrap();
    assert_eq!(read.hints.len(), 1);
    assert_eq!(
        (read.hints[0].status, read.hints[0].start, read.hints[0].end),
        (Used, Some(clamped.start), Some(clamped.end))
    );
}

fn temporal_text() -> impl Strategy<Value = String> {
    let words = [
        "last", "past", "this", "next", "a", "an", "half", "of", "few", "couple", "several", "two",
        "hundred", "and", "3", "1,000", "0.5", "days", "week", "month", "ago", "friday", "night",
        "notes", "from", "the",
    ];
    prop::collection::vec(prop::sample::select(words.to_vec()), 0..24)
        .prop_map(|words| words.join(" "))
}

proptest! {
    /// The step reader's promise: a reading bounded to a few bytes a step reports only phrases a reading of the
    /// whole text reports, and a reading resumed where a step ends, inside the phrase it leaves open, gives the
    /// steps a reading from the start gives from there.
    #[test]
    fn bounded_steps_agree_with_the_whole_reading(text in temporal_text(), max_bytes in 1usize..40) {
        let whole = temporal_phrase_spans(&text).unwrap();
        let steps = temporal_phrase_steps(&text, 0, max_bytes, OpenPhrase::default(), true).unwrap();
        for step in &steps {
            if let Some(resolved) = step.phrase {
                prop_assert!(whole.iter().any(|span| span.start == step.start && span.end == step.end
                    && span.resolved == resolved));
            }
        }
        for (at, step) in steps.iter().enumerate() {
            let resumed = temporal_phrase_steps(&text, step.end, max_bytes, step.open, true).unwrap();
            prop_assert_eq!(&resumed[..], &steps[at + 1..]);
        }
    }
}
