// PORTED FROM crates/oneiron/src/feedback/redaction.rs @ fc850abbb26 (lines 22-36, 84-98, 106-287)
//! The text filter's pure rule: a recogniser's spans applied to the exact text it was asked about, and the
//! filter run over every free text a bundle carries. The recogniser itself is the tag slot of model routing (the
//! spine's nested call); nothing here hands its input back because a filter could not run: a filter that cannot
//! run, or answers out of shape, stops the whole bundle, and nothing leaves half filtered. A recogniser that
//! found nothing proves nothing: its output is filtered text, never a judgment about what the text holds.

use crate::bundle_codec::{FeedbackBundle, FeedbackProposal};
use std::cmp::Reverse;

/// The most spans one answer of a recogniser may carry: a ceiling of the code, named in its refusal.
pub const MAX_SPANS: usize = 65_536;

/// The message a recognised span must name: a filter asks about exactly one text, sent as its only message.
const FILTER_MESSAGE: usize = 0;

/// One span a recogniser returned: the message it is about, a half-open byte range, and a label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecognisedSpan {
    pub message: usize,
    pub start: usize,
    pub end: usize,
    pub label: String,
}

/// Why a filter returned no text. No variant carries the text or a label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterRefused {
    /// The filter could not run: no recogniser, or a call that failed.
    Unavailable,
    /// A span names another message than the one the filter sent.
    OtherMessage { message: usize },
    /// A span is empty, runs past the text or splits a character.
    BadRange { start: usize, end: usize },
    /// A span's label is blank or holds whitespace, a control character or a bracket.
    BadLabel { start: usize, end: usize },
    /// The answer carries more spans than [`MAX_SPANS`].
    TooManySpans,
}

/// Whether a recognised span labelled `label` is replaced by `[label]`: every label is (the old "FIX 4489
/// redaction label policy"). A ruling on labels changes this line.
const fn redacts_label(_label: &str) -> bool {
    true
}

/// One span against the text it claims to cover.
fn check_span(text: &str, span: &RecognisedSpan) -> Result<(), FilterRefused> {
    if span.message != FILTER_MESSAGE {
        return Err(FilterRefused::OtherMessage { message: span.message });
    }
    if span.start >= span.end || text.get(span.start..span.end).is_none() {
        return Err(FilterRefused::BadRange { start: span.start, end: span.end });
    }
    let label_in_shape = !span.label.is_empty() && !span.label.chars().any(|c| c.is_whitespace() || c.is_control() || c == '[' || c == ']');
    if label_in_shape { Ok(()) } else { Err(FilterRefused::BadLabel { start: span.start, end: span.end }) }
}

/// The one label a group of overlapping or nested spans is replaced by: the label of its first member, in the
/// group's order, that the label policy redacts. `None` when no member redacts: the union stays as written.
fn union_label<'a>(group: &[&'a RecognisedSpan]) -> Option<&'a str> {
    group.iter().map(|span| span.label.as_str()).find(|label| redacts_label(label))
}

/// Applies a recogniser's spans to the exact text it was asked about. Any span out of shape rejects the whole
/// answer. Spans that overlap or nest are one group, replaced as their union (the old "FIX 5211
/// OVERLAP_SPANS_UNION") by one `[label]`. Every byte outside the spans stays as written. No spans is an answer
/// like any other.
pub fn apply_recognised_spans(text: &str, spans: &[RecognisedSpan]) -> Result<String, FilterRefused> {
    if spans.len() > MAX_SPANS {
        return Err(FilterRefused::TooManySpans);
    }
    for span in spans {
        check_span(text, span)?;
    }
    // Ordered by start, the longest first, so a group opens on the span that reaches furthest from its start.
    let mut ordered: Vec<&RecognisedSpan> = spans.iter().collect();
    ordered.sort_by_key(|span| (span.start, Reverse(span.end)));
    let slice = |start: usize, end: usize| text.get(start..end).ok_or(FilterRefused::BadRange { start, end });
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut rest = ordered.as_slice();
    while let Some(first) = rest.first() {
        // A span joins the group while it starts before the group's end.
        let mut end = first.end;
        let members = rest
            .iter()
            .take_while(|span| {
                let joins = span.start < end;
                if joins {
                    end = end.max(span.end);
                }
                joins
            })
            .count();
        let (group, next) = rest.split_at(members);
        out.push_str(slice(cursor, first.start)?);
        match union_label(group) {
            Some(label) => {
                out.push('[');
                out.push_str(label);
                out.push(']');
            }
            None => out.push_str(slice(first.start, end)?),
        }
        cursor = end;
        rest = next;
    }
    out.push_str(slice(cursor, text.len())?);
    Ok(out)
}

/// The bundle with every free text it carries (the note, a proposal's problem and fix) as `filter` returned it.
/// The rest is closed vocabulary nobody wrote as prose and leaves as built. One text the filter cannot return
/// stops the whole bundle; the refusal names the field. A bundle with no free text needs no filter.
pub fn filter_bundle(bundle: FeedbackBundle, mut filter: impl FnMut(&str) -> Result<String, FilterRefused>) -> Result<FeedbackBundle, (&'static str, FilterRefused)> {
    // Named field by field: a field added to the bundle stops this compiling until someone decides whether it is
    // free text.
    let FeedbackBundle { category, engine_version, platform, config, healer_diagnosis, user_note, proposal } = bundle;
    let mut filtered = |field: &'static str, text: &str| filter(text).map_err(|why| (field, why));
    let user_note = user_note.map(|note| filtered("user_note", &note)).transpose()?;
    let proposal = match proposal {
        None => None,
        Some(FeedbackProposal { problem, fix }) => Some(FeedbackProposal { problem: filtered("proposal problem", &problem)?, fix: filtered("proposal fix", &fix)? }),
    };
    Ok(FeedbackBundle { category, engine_version, platform, config, healer_diagnosis, user_note, proposal })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle_codec::{FeedbackCategory, FeedbackPlatform};
    use proptest::prelude::*;

    fn span(start: usize, end: usize, label: &str) -> RecognisedSpan {
        RecognisedSpan { message: 0, start, end, label: label.to_string() }
    }

    #[test]
    fn a_span_is_replaced_by_its_label_and_the_rest_stays_as_written() {
        let text = "Ask Mira Okonkwo at the Lagos office.";
        assert_eq!(apply_recognised_spans(text, &[span(4, 16, "person"), span(24, 29, "place")]).as_deref(), Ok("Ask [person] at the [place] office."));
        assert_eq!(apply_recognised_spans(text, &[]).as_deref(), Ok(text), "no spans is an answer like any other");
    }

    /// The old FIX 5211: overlapping and nested spans are one group, replaced once, by the first member's label
    /// in the group's order (by start, the longest first).
    #[test]
    fn overlapping_and_nested_spans_are_replaced_as_their_union() {
        let text = "Ask Mira Okonkwo at the Lagos office.";
        assert_eq!(apply_recognised_spans(text, &[span(9, 16, "surname"), span(4, 12, "person")]).as_deref(), Ok("Ask [person] at the Lagos office."));
        assert_eq!(apply_recognised_spans(text, &[span(4, 16, "person"), span(9, 16, "surname"), span(4, 8, "given")]).as_deref(), Ok("Ask [person] at the Lagos office."));
        // Spans that only touch are two groups.
        assert_eq!(apply_recognised_spans(text, &[span(4, 8, "given"), span(8, 16, "surname")]).as_deref(), Ok("Ask [given][surname] at the Lagos office."));
    }

    #[test]
    fn a_span_out_of_shape_rejects_the_whole_answer() {
        let text = "caf\u{e9} Mira";
        let good = span(6, 10, "person");
        for (bad, why) in [
            (RecognisedSpan { message: 1, ..good.clone() }, FilterRefused::OtherMessage { message: 1 }),
            (span(3, 3, "x"), FilterRefused::BadRange { start: 3, end: 3 }),
            (span(5, 2, "x"), FilterRefused::BadRange { start: 5, end: 2 }),
            (span(6, 99, "x"), FilterRefused::BadRange { start: 6, end: 99 }),
            // Byte 4 is inside the two bytes of the accented letter.
            (span(4, 6, "x"), FilterRefused::BadRange { start: 4, end: 6 }),
            (span(6, 10, ""), FilterRefused::BadLabel { start: 6, end: 10 }),
            (span(6, 10, "a b"), FilterRefused::BadLabel { start: 6, end: 10 }),
            (span(6, 10, "a]"), FilterRefused::BadLabel { start: 6, end: 10 }),
            (span(6, 10, "[a"), FilterRefused::BadLabel { start: 6, end: 10 }),
            (span(6, 10, "a\u{7}"), FilterRefused::BadLabel { start: 6, end: 10 }),
        ] {
            assert_eq!(apply_recognised_spans(text, &[good.clone(), bad]), Err(why));
        }
        assert_eq!(apply_recognised_spans("x", &vec![span(0, 1, "l"); MAX_SPANS + 1]), Err(FilterRefused::TooManySpans));
    }

    fn bundle(note: Option<&str>, proposal: Option<(&str, &str)>) -> FeedbackBundle {
        FeedbackBundle {
            category: FeedbackCategory::Bug,
            engine_version: "0.1.0".into(),
            platform: FeedbackPlatform { os: "linux".into(), arch: "x86_64".into(), family: "unix".into() },
            config: None,
            healer_diagnosis: None,
            user_note: note.map(str::to_string),
            proposal: proposal.map(|(problem, fix)| FeedbackProposal { problem: problem.into(), fix: fix.into() }),
        }
    }

    #[test]
    fn every_free_text_of_a_bundle_is_filtered_and_one_failure_stops_the_whole_bundle() {
        let upper = |text: &str| Ok(text.to_uppercase());
        let filtered = filter_bundle(bundle(Some("a note"), Some(("a problem", "a fix"))), upper).expect("filtered");
        assert_eq!(filtered.user_note.as_deref(), Some("A NOTE"));
        assert_eq!(filtered.proposal, Some(FeedbackProposal { problem: "A PROBLEM".into(), fix: "A FIX".into() }));
        assert_eq!(filtered.engine_version, "0.1.0", "closed vocabulary leaves as built");
        // A filter that fails on the last text stops the bundle and names the field.
        let fails_on_the_fix = |text: &str| if text == "a fix" { Err(FilterRefused::Unavailable) } else { Ok(text.to_string()) };
        assert_eq!(filter_bundle(bundle(Some("a note"), Some(("a problem", "a fix"))), fails_on_the_fix).err(), Some(("proposal fix", FilterRefused::Unavailable)));
        // A bundle with no free text needs no filter.
        let never = |_: &str| -> Result<String, FilterRefused> { panic!("no free text is filtered") };
        assert!(filter_bundle(bundle(None, None), never).is_ok());
    }

    proptest! {
        /// Whatever spans a recogniser returns inside the secret parts of a text (whole, partial, overlapping,
        /// in any order): no character of a covered range is in the output, every character outside the
        /// covered ranges is, in order, and each group of overlapping spans becomes exactly one label.
        #[test]
        fn no_covered_byte_survives_and_every_other_byte_stays(parts in proptest::collection::vec(("[a-m ]{0,12}", "[N-Z]{1,12}"), 1..6), extra in proptest::collection::vec((0usize..6, 0usize..12, 1usize..12), 0..8), seed in 0u64..1000) {
            let mut text = String::new();
            let mut spans = Vec::new();
            let mut secrets = Vec::new();
            for (plain, secret) in &parts {
                text.push_str(plain);
                secrets.push((text.len(), text.len() + secret.len()));
                spans.push(span(text.len(), text.len() + secret.len(), "l1"));
                text.push_str(secret);
            }
            // Extra spans nested inside a secret part, so every group is one secret part.
            for (part, from, len) in extra {
                let (start, end) = secrets[part % secrets.len()];
                let nested_start = (start + from).min(end - 1);
                let nested_end = (nested_start + len).min(end);
                spans.push(span(nested_start, nested_end, "l2"));
            }
            // The answer's order is the recogniser's: any rotation gives the same text.
            let turn = (seed as usize) % spans.len();
            spans.rotate_left(turn);
            let filtered = apply_recognised_spans(&text, &spans).expect("in shape");
            // Which member's label a group carries is the group's order (of two spans over one range, the one
            // the recogniser named first): the property is about the bytes, so both labels read as one.
            let expected: String = parts.iter().map(|(plain, _)| format!("{plain}[l1]")).collect();
            prop_assert_eq!(&filtered.replace("[l2]", "[l1]"), &expected);
            prop_assert!(!filtered.chars().any(|c| ('N'..='Z').contains(&c)), "no covered character survives");
        }
    }
}
