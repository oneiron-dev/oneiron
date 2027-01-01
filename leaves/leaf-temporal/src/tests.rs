use proptest::prelude::*;

use super::{
    OpenPhrase, TEMPORAL_MAX_PHRASE_BYTES, TEMPORAL_MAX_PHRASES, TEMPORAL_MAX_REFERENCE_SECS,
    TEMPORAL_MAX_TEXT_BYTES,
    TemporalHintStatus::{Future, Unresolved, Used},
    TemporalPhraseSpan, TemporalReference,
    TemporalRefusal::*,
    TimeRange, parse_temporal_expression as resolve, temporal_hints_from_query as query,
    temporal_phrase_spans as spans, temporal_phrase_steps as steps,
};

const UTC: TemporalReference = TemporalReference::utc(1_710_504_000); // Friday, 2024-03-15 12:00 UTC

fn range(start: u64, end: u64) -> TimeRange {
    TimeRange { start, end }
}

#[test]
fn direct_resolve_refuses_an_out_of_range_reference_time_f30() {
    for phrase in [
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
        let at = |now| resolve(phrase, TemporalReference::utc(now));
        let last = TEMPORAL_MAX_REFERENCE_SECS;
        assert!(at(last).is_ok(), "{phrase}");
        for now in [last + 1, u64::MAX] {
            assert_eq!(at(now), Err(ReferenceOutOfRange), "{phrase}");
        }
    }
}

#[test]
fn standalone_phrases_and_calendar_boundaries() {
    let read = |s| resolve(s, UTC);
    assert_eq!(read("last 2 weeks"), Ok(range(1_709_294_400, UTC.now)));
    assert_eq!(read(" "), Err(Empty));
    for phrase in ["last several weeks", "yesterday at noon", "next steps"] {
        let expression = phrase.to_owned();
        assert_eq!(read(phrase), Err(Unsupported { expression }));
    }
    for phrase in ["60 years ago", "10,000 weeks ago", "300 quarters ago"] {
        assert_eq!(read(phrase), Err(BeforeEpoch), "{phrase}");
    }
    // Only Thursday through Sunday of this week fall in 1970.
    assert_eq!(read("2828 weeks ago"), Ok(range(0, 4 * 86_400 - 1)));
}

#[test]
fn friday_at_0200_utc_is_still_thursday_in_the_west() {
    let now = TemporalReference::utc(1_710_468_000);
    let local_day = |text, offset| {
        let mut zone = now;
        zone.utc_offset_secs = offset;
        resolve(text, zone)
    };
    let friday = range(1_710_478_800, 1_710_565_199);
    let west = -5 * 3_600;
    let thursday = range(1_710_392_400, 1_710_478_799);
    let following = range(1_711_065_600, 1_711_151_999);
    assert_eq!(local_day("next friday", west), Ok(friday));
    assert_eq!(local_day("this friday", west), Ok(friday));
    assert_eq!(local_day("today", west), Ok(thursday));
    assert_eq!(local_day("next friday", 0), Ok(following));
    for offset in [-64_801, 64_801] {
        assert_eq!(local_day("today", offset), Err(ZoneOutOfRange));
    }
    let invalid = TemporalReference {
        week_start: 7,
        ..now
    };
    assert_eq!(resolve("today", invalid), Err(WeekStartOutOfRange));
}

#[test]
fn which_phrases_affect_the_query_window() {
    for text in [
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
        assert_eq!(query(text, UTC), Ok(Default::default()), "{text}");
    }
    for phrase in [
        "last several weeks",
        "half a year ago",
        "half of a year ago",
        "0.5 days ago",
        ".5 days ago",
    ] {
        let report = query(&format!("notes from {phrase}"), UTC).unwrap();
        assert_eq!(report.range, None);
        assert_eq!(report.hints.len(), 1);
        let hint = &report.hints[0];
        assert_eq!((hint.phrase.as_str(), hint.status), (phrase, Unresolved));
    }
    let yesterday = range(1_710_374_400, 1_710_460_799);
    for (prefix, status, window) in [
        ("60 years ago", Unresolved, yesterday),
        ("tomorrow", Future, yesterday),
        ("recent", Used, range(1_709_899_200, UTC.now)),
    ] {
        let report = query(&format!("{prefix}, decided yesterday"), UTC).unwrap();
        let [first, second] = report.hints.as_slice() else {
            panic!("{report:?}")
        };
        assert_eq!((first.phrase.as_str(), first.status), (prefix, status));
        assert_eq!(first.start.is_none(), status == Unresolved);
        assert_eq!((second.phrase.as_str(), second.status), ("yesterday", Used));
        assert_eq!(second.start, Some(yesterday.start));
        assert_eq!(report.range, Some(window));
    }
}

#[test]
fn text_phrase_and_count_limits() {
    let phrase = format!("last {} weeks", "1".repeat(TEMPORAL_MAX_PHRASE_BYTES));
    assert_eq!(resolve(&phrase, UTC), Err(PhraseTooLong));
    let text = "a".repeat(TEMPORAL_MAX_TEXT_BYTES + 1);
    assert_eq!(query(&text, UTC), Err(TextTooLong));
    assert_eq!(spans(&text), Err(TextTooLong));
    let partial = |s: &str| steps(s, 0, 64, OpenPhrase::default(), true);
    assert_eq!(partial(&text), Err(TextTooLong));

    let text = "one hundred and one ".repeat(TEMPORAL_MAX_TEXT_BYTES / 24) + "days ago";
    let clamped = query(&text, UTC).unwrap();
    let expected = resolve("ten thousand days ago", UTC).unwrap();
    assert_eq!(clamped.hints.len(), 1);
    let hint = &clamped.hints[0];
    assert_eq!(hint.status, Used);
    assert_eq!(
        hint.start.zip(hint.end),
        Some((expected.start, expected.end))
    );
    assert_eq!(clamped.range, Some(expected));

    let full = "today ".repeat(TEMPORAL_MAX_PHRASES);
    assert_eq!(spans(&full).unwrap().len(), TEMPORAL_MAX_PHRASES);
    assert_eq!(query(&full, UTC).unwrap().hints.len(), TEMPORAL_MAX_PHRASES);
    let over = full + "today";
    assert_eq!(spans(&over), Err(TooManyPhrases));
    assert_eq!(query(&over, UTC), Err(TooManyPhrases));
    let parts = partial(&over).unwrap();
    let count = parts.iter().filter(|s| s.phrase.is_some()).count();
    assert_eq!(count, TEMPORAL_MAX_PHRASES + 1);
}

fn word() -> impl Strategy<Value = &'static str> {
    let vocabulary = "last past this next a an half of few couple several two hundred and \
                      3 1,000 .5 0.5 days week month years ago friday night today Tomorrow \
                      YESTERDAY recent notes from the";
    prop::sample::select(vocabulary.split_ascii_whitespace().collect::<Vec<_>>())
}

fn text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![3 => word().prop_map(str::to_owned), 1 => "\\PC{0,4}"];
    let gap = prop::sample::select(vec![" ", "", ", ", ".", "-", "é", "  "]);
    prop::collection::vec((piece, gap), 0..32)
        .prop_map(|parts| parts.into_iter().map(|(word, gap)| word + gap).collect())
}

proptest! {
    #[test]
    fn bounded_steps_agree_with_the_whole_reading(
        words in prop::collection::vec(word(), 0..24),
        budget in 1usize..40
    ) {
        let text = words.join(" ");
        let whole = spans(&text).unwrap();
        for width in [budget, text.len()] {
            let parts = steps(&text, 0, width, OpenPhrase::default(), true).unwrap();
            let reported: Vec<_> = parts.iter().filter_map(|s| Some(TemporalPhraseSpan {
                start: s.start, end: s.end, resolved: s.phrase?,
            })).collect();
            if width >= text.len() {
                prop_assert_eq!(&reported, &whole);
            }
            prop_assert!(reported.iter().all(|span| whole.contains(span)));
            for (at, step) in parts.iter().enumerate() {
                let resumed = steps(&text, step.end, width, step.open, true).unwrap();
                prop_assert_eq!(&resumed[..], &parts[at+1..]);
            }
        }
    }

    #[test]
    fn each_span_reads_the_same_in_isolation(text in text()) {
        let found = spans(&text).unwrap();
        let report = query(&text, UTC).unwrap();
        prop_assert_eq!(&found, &spans(&text).unwrap());
        prop_assert_eq!(&report, &query(&text, UTC).unwrap());
        prop_assert_eq!(report.hints.len(), found.len());
        let mut end = 0;
        for (span, hint) in found.iter().zip(&report.hints) {
            prop_assert!(end <= span.start && span.start < span.end);
            let slice = &text[span.start..span.end];
            prop_assert_eq!(query(slice, UTC).unwrap().hints, std::slice::from_ref(hint));
            end = span.end;
        }
    }

    #[test]
    fn the_window_covers_every_used_range(text in text(), utc_offset_secs in -64_800..=64_800i32) {
        let report = query(&text, TemporalReference { utc_offset_secs, ..UTC }).unwrap();
        for hint in &report.hints {
            prop_assert_eq!(hint.start.is_none(), hint.status == Unresolved);
            prop_assert_eq!(hint.end.is_none(), hint.status == Unresolved);
            prop_assert!(hint.start <= hint.end);
        }
        let used = report.hints.iter().filter(|hint| hint.status == Used);
        let start = used.clone().filter_map(|h| h.start).min();
        let end = used.filter_map(|h| h.end).max();
        prop_assert_eq!(report.range, start.zip(end).map(|(lo, hi)| range(lo, hi)));
    }
}
