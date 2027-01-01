// PORTED FROM crates/oneiron/src/dreamer_consolidation/executor/extraction/quote_binding.rs @ fc850abbb26
// (the brief's section 8: `claim-extraction` ports this rule for itself; this pack runs the same rule again
// at settle and shares no code with it)
//! Exact-quote evidence (FIX 7506): the words a candidate cites are found in the pinned source's text, and
//! bind its byte range. A quote is never repaired, never matched at its first occurrence and never widened to
//! its whole source: one occurrence binds, two or more are ambiguous, none is not found. Exact bytes first;
//! only when they occur nowhere, each run of Unicode whitespace is folded to one space on both sides (no case,
//! punctuation or Unicode normalization) and the match mapped back to the source's own bytes, under the same
//! rule. At settle the bound range must be the span the candidate names.

/// Ceiling of a source's text, in bytes: the whitespace fold keeps a range for each character.
pub const TEXT_BYTES_AT_MOST: usize = 4 << 20;

/// Where a quote binds, or why it does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuoteBinding {
    /// The one place in the text the quote names, as UTF-8 byte offsets on character boundaries.
    Bound { start: usize, end: usize },
    EmptyQuote,
    QuoteNotFound,
    QuoteAmbiguous,
    /// The text is longer than [`TEXT_BYTES_AT_MOST`].
    TextTooLong,
}

/// Binds `quote` in `text`.
pub fn bind_quote(text: &str, quote: &str) -> QuoteBinding {
    if quote.is_empty() {
        return QuoteBinding::EmptyQuote;
    }
    if text.len() > TEXT_BYTES_AT_MOST {
        return QuoteBinding::TextTooLong;
    }
    let found = match exact(text, quote) {
        Found::Absent => folded(text, quote),
        found => found,
    };
    match found {
        Found::One(start, end) => QuoteBinding::Bound { start, end },
        Found::Many => QuoteBinding::QuoteAmbiguous,
        Found::Absent => QuoteBinding::QuoteNotFound,
    }
}

/// At settle: the quote binds in the pinned source's text, and exactly at the span the candidate names.
/// Anything else (not found, ambiguous, bound elsewhere, empty) is the refusal `consolidate.quote_not_found`
/// for that candidate alone.
pub fn quote_is_at_span(text: &str, quote: &str, span: (usize, usize)) -> bool {
    bind_quote(text, quote) == QuoteBinding::Bound { start: span.0, end: span.1 }
}

enum Found {
    Absent,
    One(usize, usize),
    Many,
}

/// Every occurrence of the nonempty `quote` in `text`, overlapping ones counted too; stops at the second.
fn exact(text: &str, quote: &str) -> Found {
    let mut found = Found::Absent;
    let mut from = 0;
    while let Some(at) = text.get(from..).and_then(|rest| rest.find(quote)) {
        let start = from + at;
        if matches!(found, Found::One(..)) {
            return Found::Many;
        }
        found = Found::One(start, start + quote.len());
        from = start + text[start..].chars().next().map_or(1, char::len_utf8);
    }
    found
}

/// [`exact`] with each whitespace run folded to one space, its match mapped back to `text`'s own bytes.
fn folded(text: &str, quote: &str) -> Found {
    let (folded_text, spans) = fold(text);
    let (folded_quote, _) = fold(quote);
    match exact(&folded_text, &folded_quote) {
        Found::One(start, end) => {
            let first = spans.get(spans.partition_point(|span| span.0 < start));
            let last = spans.partition_point(|span| span.0 < end).checked_sub(1).and_then(|at| spans.get(at));
            match (first, last) {
                (Some(first), Some(last)) => Found::One(first.1, last.2),
                _ => Found::Absent,
            }
        }
        other => other,
    }
}

/// `text` with each whitespace run folded to one space, and for each folded character its offset in the
/// folded text and the byte range of `text` it stands for.
fn fold(text: &str) -> (String, Vec<(usize, usize, usize)>) {
    let mut folded = String::with_capacity(text.len());
    let mut spans: Vec<(usize, usize, usize)> = Vec::new();
    let mut in_space = false;
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        if c.is_whitespace() {
            if in_space {
                if let Some(last) = spans.last_mut() {
                    last.2 = end;
                }
                continue;
            }
            in_space = true;
            spans.push((folded.len(), at, end));
            folded.push(' ');
        } else {
            in_space = false;
            spans.push((folded.len(), at, end));
            folded.push(c);
        }
    }
    (folded, spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn one_occurrence_binds_two_are_ambiguous_none_is_not_found() {
        assert_eq!(bind_quote("I moved to Kyoto.", "to Kyoto"), QuoteBinding::Bound { start: 8, end: 16 });
        assert_eq!(bind_quote("tea, tea", "tea"), QuoteBinding::QuoteAmbiguous);
        assert_eq!(bind_quote("aaa", "aa"), QuoteBinding::QuoteAmbiguous, "overlapping occurrences count");
        assert_eq!(bind_quote("I moved", "Kyoto"), QuoteBinding::QuoteNotFound);
        assert_eq!(bind_quote("I moved", ""), QuoteBinding::EmptyQuote);
        assert_eq!(bind_quote("I MOVED", "i moved"), QuoteBinding::QuoteNotFound, "no case folding");
    }

    /// The fold is a fallback only, and maps back to the source's own bytes, whitespace run included.
    #[test]
    fn folded_whitespace_maps_back_to_the_source_bytes() {
        let text = "moved\n\t to  Kyoto";
        assert_eq!(bind_quote(text, "moved to Kyoto"), QuoteBinding::Bound { start: 0, end: text.len() });
        assert_eq!(bind_quote("é  à", "é à"), QuoteBinding::Bound { start: 0, end: "é  à".len() });
        assert_eq!(bind_quote("a  b a b", "a b"), QuoteBinding::Bound { start: 5, end: 8 }, "the exact match wins over the folded");
    }

    #[test]
    fn at_settle_the_quote_must_bind_at_the_named_span() {
        let text = "I moved to Kyoto.";
        assert!(quote_is_at_span(text, "Kyoto", (11, 16)));
        assert!(!quote_is_at_span(text, "Kyoto", (0, 5)));
        assert!(!quote_is_at_span("Kyoto, Kyoto", "Kyoto", (0, 5)));
        assert_eq!(bind_quote(&"a".repeat(TEXT_BYTES_AT_MOST + 1), "b"), QuoteBinding::TextTooLong);
    }

    proptest! {
        #[test]
        fn a_bound_range_holds_the_quote(text in "[a-c é\n]{0,40}", quote in "[a-c é]{1,6}") {
            let hits = text.char_indices().filter(|(i, _)| text[*i..].starts_with(&quote)).count();
            let result = bind_quote(&text, &quote);
            if hits > 1 {
                prop_assert_eq!(result, QuoteBinding::QuoteAmbiguous);
            } else if hits == 1 {
                let start = text.find(&quote).unwrap();
                prop_assert_eq!(result, QuoteBinding::Bound { start, end: start + quote.len() });
            }
            if let QuoteBinding::Bound { start, end } = result {
                let found = text.get(start..end).expect("character boundaries");
                let words = |s: &str| format!("<{s}>").split_whitespace().collect::<Vec<_>>().join(" ");
                prop_assert_eq!(words(found), words(&quote));
            }
        }
    }
}
