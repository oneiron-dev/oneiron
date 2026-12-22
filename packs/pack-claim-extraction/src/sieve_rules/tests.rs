// PORTED FROM crates/oneiron/src/dreamer_wake/sieve/tests.rs @ fc850abbb26
//! The rule cases of `crates/oneiron/src/dreamer_wake/sieve/tests.rs` that read no vault: the segmented
//! reading against one window, the phrases the query reader reads (Sol R13), the cuts of a long text, and a
//! word with no space (Sol R10), read here through the rules alone.

use super::{Carry, RuleClass, RuleSpan, Rules, SieveBounds};
use core_pack_api::temporal::temporal_phrase_spans;

/// The spans of `text` read in one window: what a segmented reading of it gives.
fn read_whole(rules: &Rules, text: &str) -> Vec<RuleSpan> {
    rules
        .read(text, (0, text.len()), Carry::default(), true)
        .spans
}

/// The spans of `text` read a segment at a time, and how many segments it took.
fn read_segmented(rules: &Rules, text: &str) -> (Vec<RuleSpan>, usize) {
    let (mut at, mut carry, mut spans, mut segments) = (0, Carry::default(), Vec::new(), 0);
    while at < text.len() {
        let segment = rules
            .segment(text, at, carry)
            .expect("a segment starts on a character");
        assert!(
            segment.read <= SieveBounds::TODAY.window(),
            "a segment reads within the window"
        );
        spans.extend(segment.spans);
        (at, carry, segments) = (segment.end, segment.carry, segments + 1);
    }
    (spans, segments)
}

#[derive(Debug, PartialEq)]
enum Kind {
    Date,
    Name,
}

fn flags(rules: &Rules, text: &str) -> Vec<(Kind, String)> {
    read_segmented(rules, text)
        .0
        .iter()
        .map(|span| {
            let kind = if span.class.is_date() {
                Kind::Date
            } else {
                Kind::Name
            };
            (kind, text[span.start..span.end].to_owned())
        })
        .collect()
}

/// Sol R10 (P2): a word with no space in it ran past the bound whole. A segment cuts such a word at the segment
/// size and drops what runs across the cut, so every pass stays within the bound, and the read goes on to what
/// follows the word.
#[test]
fn a_word_with_no_space_is_read_within_the_bound_sol_r10() {
    let rules = Rules::default();
    let text = "アリス".repeat(20_000) + " Alice arrives.";
    let (_, segments) = read_segmented(&rules, &text);
    assert!(segments > 2, "the word takes more than one segment");
    assert_eq!(flags(&rules, &text), [(Kind::Name, "Alice".to_owned())]);
}

/// A fence across a cut, a phrase the character before a segment read as a word of its own, a chain of
/// overlapping dates, and a long run of number words read differently a segment at a time than in one window.
/// A segment keeps every span that starts in it, and each rule reads on in the next from where it stood, so
/// each text below reads span for span as one window reads it.
#[test]
fn a_long_text_reads_a_segment_at_a_time_as_in_one_window() {
    let rules = Rules::default();
    let fence = " ".repeat(5_000) + "```\nAlice 2026-10-12\n```\nBob arrives.";
    let phrase = "x".repeat(4_095) + "a few days ago " + &"x ".repeat(300);
    let texts = [
        fence.clone(),
        phrase.clone(),
        "May 5 June 6 July 7 ".repeat(300),
        "1/2/3/4 ".repeat(1_000),
        "2026年10月12日".repeat(400),
        "one ".repeat(1_025) + "days ago " + &"x ".repeat(300),
        "last week, next Tuesday and 3 days ago ".repeat(300),
        "A".repeat(4_090) + "-2026-10-12 " + &"x ".repeat(300),
        "ア".repeat(1_366) + "、アリス。" + &"x ".repeat(1_000),
        "Aa ".repeat(1_400) + "x Bob arrives. " + &"x ".repeat(300),
        "x".repeat(4_095) + "-Alice arrives. " + &"x ".repeat(400),
        "a_".repeat(2_048) + "2026-10-12 ok. " + &"x ".repeat(400),
        "`Alice` and Bob ".repeat(1_000),
        "Alice Smith met Bob on May 5. ".repeat(500),
    ];
    for text in &texts {
        let head: String = text.chars().take(16).collect();
        assert_eq!(
            read_segmented(&rules, text).0,
            read_whole(&rules, text),
            "{head}"
        );
    }
    let read = |text: &str| -> Vec<String> {
        read_segmented(&rules, text)
            .0
            .iter()
            .map(|span| text[span.start..span.end].to_owned())
            .collect()
    };
    assert_eq!(read(&fence), ["Bob"]);
    assert_eq!(read(&phrase), ["few days ago"]);
}

/// Sol R13 (P2): the character before a segment read `.5` as a number the text does not hold there, and the
/// bounded phrase steps read the end of a long count as a count of its own (`one days ago` out of 1,025
/// `one`s). The sieve flags the phrases the query reader reads in the whole text, no longer than a step (the
/// rule's 256 bytes), and reads past a longer one whole: in one window or many. The texts after the repros are
/// drawn from the grammar's words, gaps around a step's bound and a window's reach, long counts and long words,
/// from a fixed seed.
#[test]
fn the_sieve_reads_the_phrases_the_query_reader_reads_sol_r13() {
    let rules = Rules::default();
    let mut texts = vec![
        "x".repeat(4_095) + ".5 days ago " + &"x ".repeat(300),
        "one ".repeat(1_025) + "days ago " + &"x ".repeat(300),
        ("last".to_owned() + &" ".repeat(300) + "3 days ago, ").repeat(40),
    ];
    let words: Vec<&str> = "last past this next a an couple few half several of one twenty \
        hundred thousand and 3 1,000 .5 day days weeks minute second ago night morning \
        yesterday today recent x the"
        .split_whitespace()
        .collect();
    let mut seed: u64 = 0x5eed;
    let mut below = |bound: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(seed >> 33).expect("31 bits") % bound
    };
    for _ in 0..48 {
        let mut text = String::new();
        while text.len() < 12_000 {
            match below(16) {
                0 => text.push_str(&"one ".repeat(below(1_200))),
                1 => text.push_str(&" ".repeat(below(700))),
                2 => text.push_str(&"x".repeat(below(3_000))),
                _ => {}
            }
            text.push_str(words[below(words.len())]);
            text.push_str([" ", " ", ", ", ". ", "-"][below(5)]);
        }
        texts.push(text);
    }
    let dates = |spans: Vec<RuleSpan>| -> Vec<(usize, usize, bool)> {
        spans
            .iter()
            .map(|span| (span.start, span.end, span.class == RuleClass::RelativeDate))
            .collect()
    };
    for text in &texts {
        let phrases: Vec<(usize, usize, bool)> = temporal_phrase_spans(text)
            .expect("a short text is read")
            .into_iter()
            .filter(|phrase| phrase.end - phrase.start <= 256)
            .map(|phrase| (phrase.start, phrase.end, phrase.resolved))
            .collect();
        let head: String = text.chars().take(24).collect();
        assert_eq!(dates(read_whole(&rules, text)), phrases, "whole: {head}");
        assert_eq!(
            dates(read_segmented(&rules, text).0),
            phrases,
            "segmented: {head}"
        );
    }
    assert_eq!(
        dates(read_segmented(&rules, &texts[0]).0),
        [(4_096, 4_106, true)]
    );
    assert!(read_segmented(&rules, &texts[1]).0.is_empty());
}
