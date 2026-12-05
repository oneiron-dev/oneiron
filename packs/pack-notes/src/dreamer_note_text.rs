// PORTED FROM crates/oneiron/src/dreamer_consolidation/note_text.rs @ fc850abbb26
//! The text of a note as the Dreamer may read it (FIX 907): one projection serves the review and
//! the evidence of a summary. A note whose extraction default (its kind's, or its own override)
//! keeps the Dreamer out is not read; an after-seal note is read only once sealed; a sealed pad is
//! read with its scratch lines blanked. A text past the bound lands as ordered parts. Also ported
//! from `crates/oneiron/src/dreamer_consolidation/note_parts.rs`.
// CHOICE[NOTE-3] the classing of notes is the Dreamer's job; this pack calls no model.

use crate::note_kinds::Extraction;
use crate::pad_lines::pad_review_text;
use std::ops::Range;

/// The smallest part bound: the longest UTF-8 character, so every part holds one.
pub const PART_MIN_BYTES: usize = 4;

/// How a note was read for the Dreamer; its name goes into the text's fingerprint beside the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DreamerReadMode {
    Allowed,
    Sealed,
    SealedPad,
}

impl DreamerReadMode {
    /// The name the old fingerprint took (`allowed`, `sealed`, `sealed_pad`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Sealed => "sealed",
            Self::SealedPad => "sealed_pad",
        }
    }
}

/// A note's text as the Dreamer reads it; for a sealed pad, `keep` holds the byte range of each
/// keep line's text, which is always offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DreamerNoteText {
    pub mode: DreamerReadMode,
    pub text: String,
    pub keep: Vec<Range<usize>>,
}

/// The text the Dreamer may read of a note, or `None`: extraction allowed reads the text; after
/// the seal reads it once sealed, a pad with its scratch lines blanked; anything else, or a text
/// that is only white space, is not read.
pub fn dreamer_note_text(markdown: &str, extraction: Extraction, sealed: bool, is_pad: bool) -> Option<DreamerNoteText> {
    let (mode, text, keep) = match (extraction, sealed) {
        (Extraction::Allowed, _) => (DreamerReadMode::Allowed, markdown.to_owned(), Vec::new()),
        (Extraction::AfterSeal, true) if is_pad => {
            let (text, keep) = pad_review_text(markdown);
            (DreamerReadMode::SealedPad, text, keep)
        }
        (Extraction::AfterSeal, true) => (DreamerReadMode::Sealed, markdown.to_owned(), Vec::new()),
        _ => return None,
    };
    (!text.trim().is_empty()).then_some(DreamerNoteText { mode, text, keep })
}

/// `text` in parts of at most `bound` bytes (at least [`PART_MIN_BYTES`]), in order. Each is cut on
/// a character boundary, at the last line break in its second half when it has one, so a line
/// stays whole where it can. A text within the bound is one part; no byte is left out.
pub fn note_parts(text: &str, bound: usize) -> Vec<&str> {
    let bound = bound.max(PART_MIN_BYTES);
    let mut parts = Vec::new();
    let mut start = 0;
    while text.len() - start > bound {
        let mut end = text.floor_char_boundary(start + bound);
        if let Some(line) = text.as_bytes()[start..end].iter().rposition(|&byte| byte == b'\n').filter(|&line| line >= bound / 2) {
            end = start + line + 1;
        }
        parts.push(&text[start..end]);
        start = end;
    }
    parts.push(&text[start..]);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_907_the_extraction_default_keeps_the_dreamer_out() {
        assert_eq!(dreamer_note_text("a", Extraction::Allowed, false, false).unwrap().mode, DreamerReadMode::Allowed);
        assert_eq!(dreamer_note_text("a", Extraction::AfterSeal, false, false), None, "not before the seal");
        assert_eq!(dreamer_note_text("a", Extraction::AfterSeal, true, false).unwrap().mode, DreamerReadMode::Sealed);
        assert_eq!(dreamer_note_text("a", Extraction::PrivateOnly, true, false), None, "a diary is private only");
        assert_eq!(dreamer_note_text("a", Extraction::Disabled, true, false), None);
        assert_eq!(dreamer_note_text("  \n", Extraction::Allowed, true, false), None);
        let pad = dreamer_note_text("[keep] x\n[scratch] y\n", Extraction::AfterSeal, true, true).unwrap();
        assert_eq!((pad.mode, pad.keep.len()), (DreamerReadMode::SealedPad, 1));
        assert!(!pad.text.contains('y'));
        assert_eq!(dreamer_note_text("[scratch] y\n", Extraction::AfterSeal, true, true), None, "only scratch lines: nothing to read");
    }

    #[test]
    fn parts_cut_at_a_line_break_in_their_second_half() {
        assert_eq!(note_parts("abc", 10), vec!["abc"]);
        assert_eq!(note_parts("aaaa\nbbbbbbbbbb", 8), vec!["aaaa\n", "bbbbbbbb", "bb"]);
        assert_eq!(note_parts("a\nbbbbbbbbbb", 8), vec!["a\nbbbbbb", "bbbb"], "a break in the first half is not used");
        assert_eq!(note_parts("éééé", 0).concat(), "éééé", "a bound under one character still makes progress");
    }

    proptest::proptest! {
        #[test]
        fn parts_keep_every_byte_and_respect_the_bound(text in "[a\né⟦]{0,60}", bound in 0usize..20) {
            let parts = note_parts(&text, bound);
            proptest::prop_assert_eq!(parts.concat(), text.clone());
            for part in &parts {
                proptest::prop_assert!(part.len() <= bound.max(PART_MIN_BYTES));
            }
        }
    }
}
