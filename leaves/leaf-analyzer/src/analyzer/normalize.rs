// COPIED FROM crates/oneiron-retrieval/src/analyzer/normalize.rs @ fc850abbb26
//! Pre-tokenization normalization helpers.
//!
//! ICU4X provides the canonical implementations; kana folding is a small
//! hand-rolled mapping (U+30A1..U+30F6 → U+3041..U+3096) because ICU4X does
//! not offer a standalone katakana→hiragana transform.
//!
//! Khmer syllables are put in UTN #61 order before NFKC ([`super::khmer`],
//! ONE-COENG). Myanmar text that [`super::zawgyi`] detects as Zawgyi is
//! converted to Unicode first (ONE-ZAWGYI).

use std::borrow::Cow;

use icu_casemap::CaseMapper;
use icu_normalizer::ComposingNormalizer;
use unicode_segmentation::UnicodeSegmentation;

use super::khmer::{self, SyllableScanner};
use super::manifest::NormalizationPolicy;
use super::zawgyi;

pub fn nfkc(input: &str) -> Cow<'_, str> {
    ComposingNormalizer::new_nfkc().normalize(input)
}

pub fn casefold(input: &str) -> Cow<'_, str> {
    // The default casefold of ASCII is its lower case.
    if input.is_ascii() {
        return match input.bytes().any(|b| b.is_ascii_uppercase()) {
            true => Cow::Owned(input.to_ascii_lowercase()),
            false => Cow::Borrowed(input),
        };
    }
    CaseMapper::new().fold_string(input)
}

pub fn kana_fold(input: &str) -> Cow<'_, str> {
    if !input.chars().any(is_katakana_in_fold_range) {
        return Cow::Borrowed(input);
    }
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if is_katakana_in_fold_range(c) {
            let folded =
                char::from_u32((c as u32) - 0x60).expect("shift stays inside hiragana block");
            out.push(folded);
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

pub fn kana_fold_overlay<'a>(input: &'a str, policy: &NormalizationPolicy) -> Option<Cow<'a, str>> {
    if !policy.kana_fold {
        return None;
    }
    match kana_fold(input) {
        Cow::Borrowed(_) => None,
        owned @ Cow::Owned(_) => Some(owned),
    }
}

fn is_katakana_in_fold_range(c: char) -> bool {
    matches!(c as u32, 0x30A1..=0x30F6)
}

/// Result of applying Zawgyi conversion, Khmer canonical order, NFKC and
/// casefold to an input, with enough metadata to remap a byte offset on the
/// normalized side back to the original.
///
/// Normalization is applied grapheme-by-grapheme so combining-mark
/// recomposition inside a cluster (e.g. halfwidth `ｶ` + `ﾞ` → `ガ`) still
/// fires, while the offset-remap step keeps token offsets pointing at the
/// *original* UTF-8 per plan §3.3. A Khmer syllable that runs across
/// graphemes (the consonant after COENG starts a new one) is one unit, so a
/// token inside a reordered syllable maps back to the whole syllable.
#[derive(Debug)]
pub struct NormalizedText<'a> {
    inner: Inner<'a>,
}

#[derive(Debug)]
enum Inner<'a> {
    Unchanged(&'a str),
    /// ASCII in lower case: every byte stands where it stood in the original.
    Lowered(String),
    Owned {
        text: String,
        /// Sorted `(norm_byte, orig_byte)` boundaries at every unit
        /// transition (a grapheme, or the graphemes of one Khmer syllable),
        /// including `(0, 0)` and `(text.len(), input.len())`.
        boundaries: Vec<(u32, u32)>,
    },
}

impl<'a> NormalizedText<'a> {
    fn unchanged(input: &'a str) -> Self {
        Self {
            inner: Inner::Unchanged(input),
        }
    }

    pub fn as_str(&self) -> &str {
        match &self.inner {
            Inner::Unchanged(s) => s,
            Inner::Lowered(text) => text.as_str(),
            Inner::Owned { text, .. } => text.as_str(),
        }
    }

    pub fn is_unchanged(&self) -> bool {
        matches!(self.inner, Inner::Unchanged(_))
    }

    /// Translate a token's start byte offset back to the original.
    ///
    /// Rounds DOWN to the preceding grapheme boundary on a mid-grapheme
    /// offset — pairs with [`Self::remap_end`] which rounds UP, so a token
    /// emitted on an interior NFKC-expanded grapheme (e.g. `㍻`→`平成`)
    /// gets pinned to the full original grapheme rather than collapsing
    /// to a zero-width span.
    pub fn remap(&self, norm_off: u32) -> u32 {
        match &self.inner {
            Inner::Unchanged(_) | Inner::Lowered(_) => norm_off,
            Inner::Owned { boundaries, .. } => {
                match boundaries.binary_search_by_key(&norm_off, |&(n, _)| n) {
                    Ok(i) => boundaries[i].1,
                    Err(i) => boundaries[i.saturating_sub(1)].1,
                }
            }
        }
    }

    /// Translate a token's end byte offset back to the original, rounding
    /// UP to the next grapheme boundary on a mid-grapheme offset.
    ///
    /// Without rounding-up, NFKC expansions like `㍻` (3 bytes, 1 grapheme)
    /// → `平成` (6 bytes, 2 graphemes) would collapse the first emitted
    /// CJK token's `byte_end=3` to original `0` (preceding boundary),
    /// violating the public `Token` invariant `byte_start < byte_end`.
    pub fn remap_end(&self, norm_off: u32) -> u32 {
        match &self.inner {
            Inner::Unchanged(_) | Inner::Lowered(_) => norm_off,
            Inner::Owned { boundaries, .. } => {
                match boundaries.binary_search_by_key(&norm_off, |&(n, _)| n) {
                    Ok(i) => boundaries[i].1,
                    Err(i) => boundaries
                        .get(i)
                        .or_else(|| boundaries.last())
                        .map_or(0, |&(_, o)| o),
                }
            }
        }
    }
}

/// Apply the pre-tokenization stage of `policy` (Zawgyi conversion and Khmer
/// canonical order, then NFKC + default casefold) to `input`, producing a
/// [`NormalizedText`].
/// Returns `Unchanged` whenever the policy is off or the transform is a
/// no-op.
pub fn normalize_with_offset_map<'a>(
    input: &'a str,
    policy: &NormalizationPolicy,
) -> NormalizedText<'a> {
    if (!policy.nfkc && !policy.casefold && !policy.khmer_coeng && !policy.myanmar_zawgyi)
        || input.is_empty()
    {
        return NormalizedText::unchanged(input);
    }

    // All-ASCII-lowercase bytes are a fixpoint of NFKC + default casefold;
    // skip the grapheme walk that would otherwise dominate the latency of
    // typical English indexing. CRLF (`\r\n`) is a 2-byte grapheme whose
    // interior byte offset rounds down/up under `Inner::Owned`, so bypass
    // `Inner::Lowered` whenever the input contains `\r\n`.
    let mut all_ascii = true;
    let mut has_upper = false;
    let mut has_crlf = false;
    let mut prev = 0u8;
    for &b in input.as_bytes() {
        if !b.is_ascii() {
            all_ascii = false;
            break;
        }
        has_upper |= b.is_ascii_uppercase();
        has_crlf |= prev == b'\r' && b == b'\n';
        prev = b;
    }
    if all_ascii && !has_upper {
        return NormalizedText::unchanged(input);
    }
    // ASCII (without CRLF 2-byte graphemes) is a fixpoint of every other step, so only capitals change.
    if policy.casefold && all_ascii && !has_crlf {
        return NormalizedText {
            inner: Inner::Lowered(input.to_ascii_lowercase()),
        };
    }
    normalize_by_unit(input, policy)
}

fn normalize_by_unit<'a>(input: &'a str, policy: &NormalizationPolicy) -> NormalizedText<'a> {
    // Build the ICU handles once; constructing them per grapheme would
    // dominate the cost of a long-document normalization pass.
    let normalizer = policy.nfkc.then(ComposingNormalizer::new_nfkc);
    let case_mapper = policy.casefold.then(CaseMapper::new);

    let mut out = String::with_capacity(input.len());
    let mut boundaries: Vec<(u32, u32)> = Vec::with_capacity(input.len() / 3 + 2);
    boundaries.push((0, 0));
    let mut changed = false;
    let khmer_coeng = policy.khmer_coeng;
    let mut syllables = khmer_coeng.then(SyllableScanner::default);
    let zawgyi_input = policy.myanmar_zawgyi && zawgyi::is_zawgyi(input);
    let mut previous_myanmar = false;

    // One unit is one grapheme, the graphemes one Khmer syllable spans, or
    // one Myanmar run of Zawgyi input.
    let mut unit_start = 0;
    let mut unit_end = 0;
    let mut normalize_unit = |start: usize, end: usize, out: &mut String| {
        let unit = &input[start..end];
        // Most of a text that is not all ASCII still is (see above).
        if unit.is_ascii() {
            let at = out.len();
            out.push_str(unit);
            if case_mapper.is_some() && unit.bytes().any(|b| b.is_ascii_uppercase()) {
                out[at..].make_ascii_lowercase();
                changed = true;
            }
            boundaries.push((out.len() as u32, end as u32));
            return;
        }
        let mut chunk: Cow<'_, str> = if khmer_coeng {
            khmer::canonical_order(unit)
        } else {
            Cow::Borrowed(unit)
        };
        if zawgyi_input
            && unit.starts_with(zawgyi::is_myanmar)
            && let Cow::Owned(s) = zawgyi::to_unicode(&chunk)
        {
            chunk = Cow::Owned(s);
        }
        if matches!(chunk, Cow::Owned(_)) {
            changed = true;
        }
        if let Some(n) = normalizer.as_ref()
            && let Cow::Owned(s) = n.normalize(&chunk)
        {
            chunk = Cow::Owned(s);
            changed = true;
        }
        if let Some(c) = case_mapper.as_ref()
            && let Cow::Owned(s) = c.fold_string(&chunk)
        {
            chunk = Cow::Owned(s);
            changed = true;
        }
        out.push_str(&chunk);
        boundaries.push((out.len() as u32, end as u32));
    };
    // Zawgyi types the vowel sign E (U+1031, a SpacingMark) before its
    // consonant, so grapheme segmentation attaches a word-initial E to the
    // space or letter before it. For Zawgyi input such a grapheme is split at
    // its first Myanmar char, so the E opens the Myanmar run it belongs to and
    // the run's offsets start at the E.
    let pieces = input.grapheme_indices(true).flat_map(|(start, grapheme)| {
        let split = if zawgyi_input {
            grapheme.find(zawgyi::is_myanmar).filter(|&at| at > 0)
        } else {
            None
        };
        let (head, tail) = grapheme.split_at(split.unwrap_or(grapheme.len()));
        [(start, head), (start + head.len(), tail)]
            .into_iter()
            .filter(|(_, piece)| !piece.is_empty())
    });
    for (orig_start, grapheme) in pieces {
        let khmer_joins = syllables
            .as_mut()
            .is_some_and(|scanner| scanner.joins_previous(grapheme));
        let myanmar = zawgyi_input && grapheme.starts_with(zawgyi::is_myanmar);
        let joins = khmer_joins || (myanmar && previous_myanmar);
        previous_myanmar = myanmar;
        if !joins && unit_end > unit_start {
            normalize_unit(unit_start, unit_end, &mut out);
            unit_start = orig_start;
        }
        unit_end = orig_start + grapheme.len();
    }
    if unit_end > unit_start {
        normalize_unit(unit_start, unit_end, &mut out);
    }

    if !changed {
        return NormalizedText::unchanged(input);
    }

    NormalizedText {
        inner: Inner::Owned {
            text: out,
            boundaries,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each unit through the ICU handles, as every unit that is not ASCII goes.
    fn by_icu(unit: &str) -> String {
        let composed = ComposingNormalizer::new_nfkc().normalize(unit).into_owned();
        CaseMapper::new().fold_string(&composed).into_owned()
    }

    #[test]
    fn the_short_ways_of_ascii_give_what_the_icu_handles_give() {
        let all: String = (0..128u8).map(char::from).collect();
        let policy = NormalizationPolicy::default();
        for text in [
            all.as_str(),
            "The Quick\r\nBROWN fox, 42 I's",
            "lower only",
            "X",
        ] {
            assert_eq!(casefold(text), CaseMapper::new().fold_string(text));
            let (short, walked) = (
                normalize_with_offset_map(text, &policy),
                normalize_by_unit(text, &policy),
            );
            assert_eq!(short.as_str(), by_icu(text));
            assert_eq!(walked.as_str(), by_icu(text));
            for (at, _) in text.grapheme_indices(true).chain([(text.len(), "")]) {
                assert_eq!(short.remap(at as u32), walked.remap(at as u32));
                assert_eq!(short.remap_end(at as u32), walked.remap_end(at as u32));
            }
        }
        let mixed = "Caf\u{e9} \u{ff21}\u{ff22}c STRASSE Stra\u{df}e \u{2460} I\u{307}";
        assert_eq!(
            normalize_with_offset_map(mixed, &policy).as_str(),
            by_icu(mixed)
        );
    }
}
