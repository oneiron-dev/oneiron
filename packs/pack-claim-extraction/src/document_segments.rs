// PORTED FROM crates/oneiron/src/ingest/docs_deep.rs @ fc850abbb26
//! Candidates from a document's segments: the read plan of lines 103 to 107, 312 to 407, 535 and 715 to 737. A
//! document is read on a named trigger, segment by segment: one reading takes at most `segments_per_read` segments
//! (the Setting `extract.docs.segments_per_read`, 32 by default, the old `DEEP_BATCH_SEGMENTS`) from where the
//! last stopped, and names the segment the next resumes from; `None` once every segment has been read. The old
//! 60 seconds after which no batch started is the core's wait, not the pack's. A claim of a segment is refused
//! when its quote is blank or not in that segment's text, and when it names the keyed predicate, which has a write
//! door of its own; the order is the old file's.

use std::ops::Range;

/// The text whose hash names a document's revision: one leading byte-order mark dropped, each `\r\n` as `\n`.
#[must_use]
pub fn transport_normalized_text(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n")
}

/// One reading of a document: the segments it takes, and where the next reading resumes (`None`: all read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentRead {
    pub segments: Range<usize>,
    pub resume: Option<usize>,
}

/// The reading that starts at segment `from` of `total`, taking at most `segments_per_read`. A `from` past the end
/// reads nothing and is done. A `segments_per_read` of 0 is read as 1, so a reading always moves.
#[must_use]
pub fn segments_to_read(total: usize, from: usize, segments_per_read: usize) -> SegmentRead {
    let start = from.min(total);
    let end = start.saturating_add(segments_per_read.max(1)).min(total);
    SegmentRead {
        segments: start..end,
        resume: (end < total).then_some(end),
    }
}

/// Why a document's claim is refused, in the old order; `None` when it may go on to its binding.
#[must_use]
pub fn segment_claim_refusal(
    quote: &str,
    segment_text: &str,
    predicate: &str,
    keyed_predicate: &str,
) -> Option<&'static str> {
    if quote.trim().is_empty() || !segment_text.contains(quote) {
        return Some("docs deep claim lacks a source quote");
    }
    if predicate == keyed_predicate {
        return Some("keyed claim requires its owned write door");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_is_read_a_bounded_number_of_segments_at_a_time_and_resumes_where_it_stopped() {
        assert_eq!(
            segments_to_read(70, 0, 32),
            SegmentRead {
                segments: 0..32,
                resume: Some(32)
            }
        );
        assert_eq!(
            segments_to_read(70, 32, 32),
            SegmentRead {
                segments: 32..64,
                resume: Some(64)
            }
        );
        assert_eq!(
            segments_to_read(70, 64, 32),
            SegmentRead {
                segments: 64..70,
                resume: None
            }
        );
        assert_eq!(
            segments_to_read(70, 99, 32),
            SegmentRead {
                segments: 70..70,
                resume: None
            }
        );
        assert_eq!(
            segments_to_read(3, 0, 0),
            SegmentRead {
                segments: 0..1,
                resume: Some(1)
            }
        );
        assert_eq!(
            segments_to_read(0, 0, 32),
            SegmentRead {
                segments: 0..0,
                resume: None
            }
        );
        assert_eq!(
            segments_to_read(usize::MAX, usize::MAX - 1, usize::MAX)
                .segments
                .end,
            usize::MAX
        );
    }

    #[test]
    fn the_revision_text_drops_one_bom_and_reads_crlf_as_lf() {
        assert_eq!(transport_normalized_text("\u{feff}a\r\nb\r"), "a\nb\r");
        assert_eq!(transport_normalized_text("\u{feff}\u{feff}a"), "\u{feff}a");
    }

    #[test]
    fn a_claim_without_its_quote_in_the_segment_or_on_the_keyed_predicate_is_refused_in_order() {
        let text = "The lease starts in May.";
        assert_eq!(
            segment_claim_refusal("starts in May", text, "lease.start", "kv"),
            None
        );
        assert_eq!(
            segment_claim_refusal("  ", text, "kv", "kv"),
            Some("docs deep claim lacks a source quote")
        );
        assert_eq!(
            segment_claim_refusal("June", text, "lease.start", "kv"),
            Some("docs deep claim lacks a source quote")
        );
        assert_eq!(
            segment_claim_refusal("May", text, "kv", "kv"),
            Some("keyed claim requires its owned write door")
        );
    }
}
