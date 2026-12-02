// PORTED FROM crates/oneiron/src/anchored_annotation/anchor_text/text.rs @ fc850abbb26
//! A plain-text file: notes, Markdown, data files and source kept as versions (the old FIX 7905, OF-511; ARCH-0078
//! "anchored review across the whole artifact family"). A span is a character span over the whole decoded file, a
//! unit is one line, and a span moves to a new version by a line diff first and a character diff inside each changed
//! run that the span meets. Old lines 17-167 and 210-229 (`TextReanchor::rebind`), with the plain-text branches of
//! `anchor_text.rs` lines 193-201 (`anchor_text`), 217-219, 299-302 (`find_text`), 709-724 (the raw byte range) and
//! 999 (`unit_texts`).

use similar::DiffTag;

use super::{CarryRefused, CharSpan, DIFF_UNITS_CEILING, bounded_diff, char_occurrences, char_slice, interned};

/// Media types read as plain text, beside every `text/*` type but HTML (HTML has its own reader). Any other
/// `application/*+json` or `application/*+xml` type reads as text too.
const TEXT_APPLICATION_TYPES: &[&str] = &[
    "application/json",
    "application/x-ndjson",
    "application/xml",
    "application/javascript",
    "application/x-javascript",
    "application/ecmascript",
    "application/typescript",
    "application/x-typescript",
    "application/x-sh",
    "application/x-shellscript",
    "application/sql",
    "application/toml",
    "application/yaml",
    "application/x-yaml",
    "application/graphql",
    "application/x-python",
    "application/x-rust",
];

/// The byte-order mark a UTF-8 file may start with; no character offset counts it.
const UTF8_BOM: &[u8] = &[0xef, 0xbb, 0xbf];

/// True when `media_type` is a plain text this module reads.
pub fn is_text_media_type(media_type: &str) -> bool {
    let base = media_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    if let Some(subtype) = base.strip_prefix("text/") {
        return !subtype.is_empty() && subtype != "html";
    }
    if let Some(subtype) = base.strip_prefix("application/") {
        return TEXT_APPLICATION_TYPES.contains(&base.as_str()) || subtype.ends_with("+json") || subtype.ends_with("+xml");
    }
    false
}

/// The file's text: UTF-8 with any leading byte-order mark left out, or `None` when the bytes are not UTF-8. Every
/// offset counts characters of this text.
pub fn decoded(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    Some(text.strip_prefix('\u{feff}').unwrap_or(text))
}

/// The words under a text span, or `None` when the spot cannot be read.
pub fn text_span(bytes: &[u8], span: CharSpan) -> Option<String> {
    char_slice(decoded(bytes)?, span.start, span.end)
}

/// The byte range of a text span in the stored bytes, counting any byte-order mark the span's characters leave out.
/// Secret marks name these stored byte offsets.
pub fn text_raw_span_byte_range(bytes: &[u8], span: CharSpan) -> Option<std::ops::Range<usize>> {
    let text = decoded(bytes)?;
    let bom = if bytes.starts_with(UTF8_BOM) { UTF8_BOM.len() } else { 0 };
    let range = super::char_span_byte_range(text, span.start, span.end)?;
    Some(range.start + bom..range.end + bom)
}

/// One unit per line, in file order: the line's span without its line break, and its words when the line holds any.
/// `None` when the bytes are not text.
pub fn text_units(bytes: &[u8]) -> Option<Vec<(CharSpan, Option<String>)>> {
    let text = decoded(bytes)?;
    let mut units = Vec::new();
    let mut at = 0_u64;
    for line in text.split_inclusive('\n') {
        let width = line.chars().count() as u64;
        let words = line.strip_suffix('\n').unwrap_or(line);
        let words = words.strip_suffix('\r').unwrap_or(words);
        let end = at + words.chars().count() as u64;
        units.push((CharSpan { start: at, end }, (end > at).then(|| words.to_owned())));
        at += width;
    }
    Some(units)
}

/// Every place in the file that holds exactly `words`, in file order, at most `max_offers` of them. Blank words, or
/// bytes that are not text, have no place.
pub fn find_in_text(bytes: &[u8], words: &str, max_offers: usize) -> Vec<CharSpan> {
    if words.trim().is_empty() {
        return Vec::new();
    }
    let Some(text) = decoded(bytes) else {
        return Vec::new();
    };
    char_occurrences(text, words, max_offers)
}

/// Character offset of each line start, plus the text's length at the end.
fn line_starts(lines: &[&str]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(lines.len() + 1);
    let mut at = 0;
    starts.push(at);
    for line in lines {
        at += line.chars().count();
        starts.push(at);
    }
    starts
}

/// Moves a span over a whole text across an edit, with the rule a Word or HTML span keeps (`span_after_edits`):
/// boundaries inside one changed run move to its edges, a partial delete shrinks the span, and a span whose words
/// were rewritten detaches (`Ok(None)`, as for a span that is empty, inverted or past the old text's end). Lines are
/// diffed first; only a changed run of lines that touches the span is diffed by character, so a long file costs a
/// line diff plus the runs the span meets.
pub fn remap_text_span(before: &str, after: &str, span: CharSpan) -> Result<Option<CharSpan>, CarryRefused> {
    let (Ok(start), Ok(end)) = (usize::try_from(span.start), usize::try_from(span.end)) else {
        return Ok(None);
    };
    let old_lines: Vec<&str> = before.split_inclusive('\n').collect();
    let new_lines: Vec<&str> = after.split_inclusive('\n').collect();
    let (old_at, new_at) = (line_starts(&old_lines), line_starts(&new_lines));
    if start >= end || end > old_at[old_lines.len()] {
        return Ok(None);
    }
    let old_chars: Vec<char> = before.chars().collect();
    let new_chars: Vec<char> = after.chars().collect();
    let mut budget = DIFF_UNITS_CEILING;
    let (old_ids, new_ids) = interned(&old_lines, &new_lines);
    let mut edits = Vec::new();
    for (tag, old, new) in bounded_diff(&old_ids, &new_ids, &mut budget)? {
        let old = old_at[old.start]..old_at[old.end];
        let new = new_at[new.start]..new_at[new.end];
        let touches = old.start <= end && start <= old.end && !old.is_empty();
        if tag == DiffTag::Equal || !touches {
            edits.push((tag, old, new));
            continue;
        }
        for (tag, inner_old, inner_new) in bounded_diff(&old_chars[old.clone()], &new_chars[new.clone()], &mut budget)? {
            edits.push((
                tag,
                old.start + inner_old.start..old.start + inner_old.end,
                new.start + inner_new.start..new.start + inner_new.end,
            ));
        }
    }
    super::span_after_edits(&old_chars, &new_chars, &edits, start, end, &mut budget)
}

/// The span's place in the next version of a plain-text file, or `Ok(None)` (the span detaches) when none of its
/// words survives or either version does not read as text.
pub fn carry_text_span(before: &[u8], after: &[u8], span: CharSpan) -> Result<Option<CharSpan>, CarryRefused> {
    let (Some(before), Some(after)) = (decoded(before), decoded(after)) else {
        return Ok(None);
    };
    remap_text_span(before, after, span)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: u64, end: u64) -> CharSpan {
        CharSpan { start, end }
    }

    /// FIX 7905: every `text/*` type but HTML, the listed application types and any `+json` or `+xml` type are plain
    /// text; parameters and case do not matter.
    #[test]
    fn plain_text_media_types_are_read_and_html_and_office_are_not() {
        for yes in ["text/plain", "text/markdown; charset=utf-8", "TEXT/CSV", "application/json", "application/ld+json", "application/atom+xml", "application/x-rust"] {
            assert!(is_text_media_type(yes), "{yes}");
        }
        for no in ["text/html", "text/", "application/pdf", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "image/png", ""] {
            assert!(!is_text_media_type(no), "{no}");
        }
    }

    #[test]
    fn a_byte_order_mark_is_left_out_of_offsets_and_counted_in_the_raw_range() {
        let bytes = b"\xef\xbb\xbfhello world";
        assert_eq!(decoded(bytes), Some("hello world"));
        assert_eq!(text_span(bytes, at(6, 11)).as_deref(), Some("world"));
        assert_eq!(text_raw_span_byte_range(bytes, at(6, 11)), Some(9..14));
        assert_eq!(text_raw_span_byte_range(b"hello world", at(6, 11)), Some(6..11));
        assert_eq!(decoded(&[0xff, 0xfe]), None);
        assert_eq!(text_span(&[0xff, 0xfe], at(0, 1)), None);
    }

    #[test]
    fn a_unit_is_one_line_without_its_line_break() {
        let units = text_units(b"one\r\n\ntwo\nthree").unwrap();
        assert_eq!(
            units,
            vec![
                (at(0, 3), Some("one".to_owned())),
                (at(5, 5), None),
                (at(6, 9), Some("two".to_owned())),
                (at(10, 15), Some("three".to_owned())),
            ]
        );
        assert_eq!(text_units(b""), Some(vec![]));
        assert_eq!(text_units(&[0xc3]), None);
    }

    #[test]
    fn exact_words_are_found_in_file_order_up_to_the_offers() {
        let bytes = "red fox\nthe red fox\nred fox".as_bytes();
        assert_eq!(find_in_text(bytes, "red fox", 16), vec![at(0, 7), at(12, 19), at(20, 27)]);
        assert_eq!(find_in_text(bytes, "red fox", 2), vec![at(0, 7), at(12, 19)]);
        assert_eq!(find_in_text(bytes, "  \n", 16), vec![]);
        assert_eq!(find_in_text(&[0xff], "a", 16), vec![]);
    }

    /// The gate's sentence 3: a comment is carried at version 2 and detached at version 3.
    #[test]
    fn a_comment_is_carried_at_version_two_and_detached_at_version_three() {
        let v1 = "# Plan\n\nShip the parser on Monday.\nThen review.\n";
        let v2 = "# Plan\n\nIntro line.\n\nShip the parser on Monday.\nThen review.\n";
        let v3 = "# Plan\n\nIntro line.\n\nWe drop it entirely.\nThen review.\n";
        let span = at(8, 33);
        assert_eq!(text_span(v1.as_bytes(), span).as_deref(), Some("Ship the parser on Monday"));
        let moved = carry_text_span(v1.as_bytes(), v2.as_bytes(), span).unwrap().unwrap();
        assert_eq!(moved, at(21, 46));
        assert_eq!(text_span(v2.as_bytes(), moved).as_deref(), Some("Ship the parser on Monday"));
        assert_eq!(carry_text_span(v2.as_bytes(), v3.as_bytes(), moved), Ok(None));
        assert_eq!(find_in_text(v3.as_bytes(), "Ship the parser on Monday", 16), vec![]);
        let gone = "# Plan\n\nIntro line.\n\nThen review.\n";
        assert_eq!(carry_text_span(v2.as_bytes(), gone.as_bytes(), moved), Ok(None));
    }

    #[test]
    fn a_span_across_lines_shrinks_to_what_a_partial_delete_leaves() {
        let before = "alpha beta\ngamma delta\nepsilon\n";
        let after = "alpha beta\nepsilon\n";
        assert_eq!(remap_text_span(before, after, at(6, 22)), Ok(Some(at(6, 11))));
    }

    #[test]
    fn a_span_that_cannot_be_read_or_a_version_not_text_detaches() {
        assert_eq!(remap_text_span("abc", "abc", at(2, 2)), Ok(None));
        assert_eq!(remap_text_span("abc", "abc", at(2, 1)), Ok(None));
        assert_eq!(remap_text_span("abc", "abc", at(1, 4)), Ok(None));
        assert_eq!(carry_text_span(b"abc", &[0xff], at(0, 3)), Ok(None));
        assert_eq!(carry_text_span(b"\xef\xbb\xbfabc", b"abc", at(0, 3)), Ok(Some(at(0, 3))));
    }

    #[test]
    fn a_change_over_the_diff_ceiling_refuses_by_its_name() {
        let before = "a\n".repeat(DIFF_UNITS_CEILING);
        let after = "b\n".repeat(DIFF_UNITS_CEILING);
        assert_eq!(
            remap_text_span(&before, &after, at(0, 1)),
            Err(CarryRefused::OverDiffUnitsCeiling { ceiling: DIFF_UNITS_CEILING })
        );
        let tail_edit = format!("{before}c\n");
        assert_eq!(remap_text_span(&before, &tail_edit, at(0, 1)), Ok(Some(at(0, 1))));
    }
}
