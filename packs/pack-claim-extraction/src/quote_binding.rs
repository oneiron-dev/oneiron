// PORTED FROM crates/oneiron/src/dreamer_consolidation/executor/extraction/quote_binding.rs @ fc850abbb26
//! Exact-quote evidence (FIX 7506). A reply cites a source by its call label and a short run of words copied
//! from it; the code finds those words in the text the call showed and binds the byte range itself. A quote is
//! never repaired, never matched at its first occurrence and never widened to its whole source: one occurrence
//! binds, two or more are ambiguous, none is not found. Exact bytes are tried first. When they occur nowhere, one
//! fallback folds each run of Unicode whitespace to one space on both sides (no case, punctuation or Unicode
//! normalization) and maps the match back to the source's own bytes, under the same rule; such a binding is
//! marked as the weaker path. A quote spanning two sources matches neither: each source is searched alone.
//! "Short" is the prompt's advice; the one ceiling is on the bytes this search holds.

/// Whether a quote found nowhere byte for byte is looked for once more with each whitespace run folded to one space.
pub const QUOTE_WHITESPACE_FOLD: bool = true;

/// The most bytes of shown text, and of quote, one binding searches. The fold holds a map entry per character,
/// so this bounds its memory; it is set far above any text one reading shows.
pub const QUOTE_SEARCH_MAX_BYTES: usize = 1 << 24;

/// What one quote binds to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteBinding {
    /// The one place in the source's shown text the quote names, as UTF-8 byte offsets on character boundaries.
    /// `whitespace_folded` is true when it was found only after folding whitespace: the weaker path.
    Bound {
        start: usize,
        end: usize,
        whitespace_folded: bool,
    },
    /// The quote is empty.
    EmptyQuote,
    /// The label names no source its call showed.
    UnknownSourceLabel,
    /// The source's shown text holds the quote nowhere.
    QuoteNotFound,
    /// The source's shown text holds the quote more than once.
    QuoteAmbiguous,
    /// The shown text or the quote is longer than [`QUOTE_SEARCH_MAX_BYTES`].
    TooLarge,
}

impl QuoteBinding {
    /// The result's name, as a refusal or a skip carries it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bound { .. } => "evidence quote bound (Bound)",
            Self::EmptyQuote => "evidence quote is empty (EmptyQuote)",
            Self::UnknownSourceLabel => {
                "evidence names a label its call did not show (UnknownSourceLabel)"
            }
            Self::QuoteNotFound => "evidence quote is not in its source (QuoteNotFound)",
            Self::QuoteAmbiguous => {
                "evidence quote occurs more than once in its source (QuoteAmbiguous)"
            }
            Self::TooLarge => "evidence quote or its source is past the search ceiling (TooLarge)",
        }
    }
}

/// Binds `quote` against what its call showed of the source the reply's label names: `None` for a label that
/// names no source the call showed, `Some("")` for a source shown with no text.
#[must_use]
pub fn bind_quote(shown_text: Option<&str>, quote: &str) -> QuoteBinding {
    if quote.is_empty() {
        return QuoteBinding::EmptyQuote;
    }
    let Some(text) = shown_text else {
        return QuoteBinding::UnknownSourceLabel;
    };
    if text.len() > QUOTE_SEARCH_MAX_BYTES || quote.len() > QUOTE_SEARCH_MAX_BYTES {
        return QuoteBinding::TooLarge;
    }
    let (found, whitespace_folded) = match exact(text, quote) {
        Found::Absent if QUOTE_WHITESPACE_FOLD => (folded(text, quote), true),
        found => (found, false),
    };
    match found {
        Found::One(start, end) => QuoteBinding::Bound {
            start,
            end,
            whitespace_folded,
        },
        Found::Many => QuoteBinding::QuoteAmbiguous,
        Found::Absent => QuoteBinding::QuoteNotFound,
    }
}

/// How often a quote occurs.
enum Found {
    Absent,
    /// Once, at these byte offsets.
    One(usize, usize),
    Many,
}

/// Every occurrence of the nonempty `quote` in `text`, overlapping ones counted too. It stops at the second, so
/// it runs at most two linear searches.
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

/// [`exact`] over `text` and `quote` with each run of Unicode whitespace folded to one space, its match mapped
/// back to `text`'s own bytes.
fn folded(text: &str, quote: &str) -> Found {
    let (folded_text, spans) = fold(text);
    let (folded_quote, _) = fold(quote);
    match exact(&folded_text, &folded_quote) {
        Found::One(start, end) => {
            let first = spans.get(spans.partition_point(|span| span.0 < start));
            let last = spans
                .partition_point(|span| span.0 < end)
                .checked_sub(1)
                .and_then(|at| spans.get(at));
            match (first, last) {
                (Some(first), Some(last)) => Found::One(first.1, last.2),
                _ => Found::Absent,
            }
        }
        other => other,
    }
}

/// `text` with each run of whitespace folded to one space, and for each folded character its byte offset in the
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

    const SHOWN: &str = "Kai said: the lease starts in May.\n\nThe  rent\tis   due monthly.";

    #[test]
    fn a_quote_found_once_binds_its_bytes_by_the_exact_path() {
        let QuoteBinding::Bound {
            start,
            end,
            whitespace_folded,
        } = bind_quote(Some(SHOWN), "lease starts in May")
        else {
            panic!("not bound");
        };
        assert_eq!(&SHOWN[start..end], "lease starts in May");
        assert!(!whitespace_folded);
    }

    /// FIX 7506: never matched at its first occurrence; two occurrences, overlapping ones too, are ambiguous.
    #[test]
    fn a_quote_found_twice_or_overlapping_is_ambiguous_never_its_first() {
        assert_eq!(
            bind_quote(Some("May and May"), "May"),
            QuoteBinding::QuoteAmbiguous
        );
        assert_eq!(bind_quote(Some("aaa"), "aa"), QuoteBinding::QuoteAmbiguous);
        assert_eq!(
            bind_quote(Some("a  b and a  b"), "a b"),
            QuoteBinding::QuoteAmbiguous
        );
        assert_eq!(
            bind_quote(Some("a  b and a b"), "a b"),
            QuoteBinding::Bound {
                start: 9,
                end: 12,
                whitespace_folded: false
            },
            "the exact path is tried first and the fold only when it finds nothing"
        );
    }

    /// FIX 7506: the fold is the weaker path, marked, mapped back to the source's own bytes, whole runs included.
    #[test]
    fn a_quote_found_only_after_folding_whitespace_binds_the_source_bytes_and_is_marked() {
        let QuoteBinding::Bound {
            start,
            end,
            whitespace_folded,
        } = bind_quote(Some(SHOWN), "The rent is due")
        else {
            panic!("not bound");
        };
        assert_eq!(&SHOWN[start..end], "The  rent\tis   due");
        assert!(whitespace_folded);
    }

    /// FIX 7506: never repaired: no case, punctuation or Unicode normalization; a quote over two sources is neither's.
    #[test]
    fn a_quote_is_never_repaired_and_a_missing_label_or_empty_quote_is_refused() {
        assert_eq!(
            bind_quote(Some(SHOWN), "the Lease"),
            QuoteBinding::QuoteNotFound
        );
        assert_eq!(
            bind_quote(Some(SHOWN), "May The"),
            QuoteBinding::QuoteNotFound
        );
        assert_eq!(
            bind_quote(Some("caf\u{e9}"), "cafe\u{301}"),
            QuoteBinding::QuoteNotFound
        );
        assert_eq!(bind_quote(None, "lease"), QuoteBinding::UnknownSourceLabel);
        assert_eq!(bind_quote(Some(SHOWN), ""), QuoteBinding::EmptyQuote);
        assert_eq!(
            bind_quote(None, ""),
            QuoteBinding::EmptyQuote,
            "the empty quote is named before the label"
        );
        assert_eq!(bind_quote(Some(""), "x"), QuoteBinding::QuoteNotFound);
    }

    #[test]
    fn a_text_past_the_ceiling_is_refused_by_name() {
        let big = "x".repeat(QUOTE_SEARCH_MAX_BYTES + 1);
        assert_eq!(bind_quote(Some(&big), "x"), QuoteBinding::TooLarge);
        assert_eq!(bind_quote(Some("x"), &big), QuoteBinding::TooLarge);
    }

    proptest! {
        /// A binding is on character boundaries, and its bytes, folded, are the quote folded.
        #[test]
        fn a_bound_range_folds_to_the_quote(text in "[a-c \t\n\u{e9}]{0,40}", from in 0usize..40, len in 1usize..8) {
            let chars: Vec<char> = text.chars().collect();
            let quote: String = chars.iter().skip(from.min(chars.len())).take(len).collect();
            prop_assume!(!quote.is_empty());
            if let QuoteBinding::Bound { start, end, whitespace_folded } = bind_quote(Some(&text), &quote) {
                prop_assert!(text.is_char_boundary(start) && text.is_char_boundary(end));
                if whitespace_folded {
                    prop_assert_eq!(fold(&text[start..end]).0, fold(&quote).0);
                } else {
                    prop_assert_eq!(&text[start..end], quote.as_str());
                }
            }
        }
    }
}
