// SPDX-License-Identifier: Apache-2.0
//! The anchor rules of ONIX0001 (layout page section 6): the total UTF-8 unit decoder, the three classes,
//! the anchors of one turn, and the guaranteed anchor of a pattern.

use super::format::{RULE_HYBRID, RULE_STRIDE_K, RULE_WORD_CJK};

/// Class of a code point: separator, CJK, word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Separator,
    Cjk,
    Word,
}

fn is_continuation(byte: u8) -> bool {
    (0x80..=0xBF).contains(&byte)
}

/// Length of the unit that starts at `i` and whether it is well formed. An ill-formed unit is one byte.
pub fn unit_len(text: &[u8], i: usize) -> (usize, bool) {
    let b = text[i];
    let at = |k: usize| text.get(i + k).copied();
    let cont = |k: usize| at(k).is_some_and(is_continuation);
    let within = |k: usize, lo: u8, hi: u8| at(k).is_some_and(|x| (lo..=hi).contains(&x));
    match b {
        0x00..=0x7F => (1, true),
        0xC2..=0xDF if cont(1) => (2, true),
        0xE0 if within(1, 0xA0, 0xBF) && cont(2) => (3, true),
        0xE1..=0xEC | 0xEE..=0xEF if cont(1) && cont(2) => (3, true),
        0xED if within(1, 0x80, 0x9F) && cont(2) => (3, true),
        0xF0 if within(1, 0x90, 0xBF) && cont(2) && cont(3) => (4, true),
        0xF1..=0xF3 if cont(1) && cont(2) && cont(3) => (4, true),
        0xF4 if within(1, 0x80, 0x8F) && cont(2) && cont(3) => (4, true),
        _ => (1, false),
    }
}

/// The code point of a well-formed unit of `n` bytes at `i`.
pub fn code_point(text: &[u8], i: usize, n: usize) -> u32 {
    let b = u32::from(text[i]);
    let low = |k: usize| u32::from(text[i + k] & 0x3F);
    match n {
        1 => b,
        2 => ((b & 0x1F) << 6) | low(1),
        3 => ((b & 0x0F) << 12) | (low(1) << 6) | low(2),
        _ => ((b & 0x07) << 18) | (low(1) << 12) | (low(2) << 6) | low(3),
    }
}

/// `onix_class_of`: ASCII letters and digits are Word, other ASCII is Separator; U+3000..U+303F is
/// Separator; kana, CJK ideographs, Hangul syllables are Cjk; everything else is Word.
pub fn class_of(cp: u32) -> Class {
    if cp < 0x80 {
        return if (cp as u8).is_ascii_alphanumeric() { Class::Word } else { Class::Separator };
    }
    if (0x3000..=0x303F).contains(&cp) {
        return Class::Separator;
    }
    let cjk = (0x3040..=0x30FF).contains(&cp)
        || (0x3400..=0x4DBF).contains(&cp)
        || (0x4E00..=0x9FFF).contains(&cp)
        || (0xAC00..=0xD7AF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0x20000..=0x3FFFF).contains(&cp);
    if cjk { Class::Cjk } else { Class::Word }
}

/// The anchors of one turn under `rule` with stride `stride`, as offsets in the turn, ascending.
/// A rule never looks across a turn boundary; an empty turn has no anchors.
pub fn scan_anchors(rule: u32, stride: u32, turn: &[u8], out: &mut Vec<u32>) {
    out.clear();
    let stride = stride.max(1) as usize;
    if rule == RULE_STRIDE_K {
        out.extend((0..turn.len()).step_by(stride).map(|p| p as u32));
        return;
    }
    debug_assert!(rule == RULE_WORD_CJK || rule == RULE_HYBRID);
    let hybrid = rule == RULE_HYBRID;
    let mut previous = Class::Separator;
    let mut last_anchor = 0usize;
    let mut i = 0;
    while i < turn.len() {
        let (n, well_formed) = unit_len(turn, i);
        let class = if well_formed { class_of(code_point(turn, i, n)) } else { Class::Word };
        let boundary = !is_continuation(turn[i])
            && (class == Class::Cjk || (class == Class::Word && previous != Class::Word));
        // Every byte of the unit is a position of the scan: a stride anchor may fall on a continuation byte.
        for p in i..i + n {
            let anchor = (p == i && boundary) || (hybrid && (p == 0 || p - last_anchor >= stride));
            if anchor {
                out.push(p as u32);
                last_anchor = p;
            }
        }
        previous = class;
        i += n;
    }
}

/// `onix_guaranteed_anchor`: the smallest position of `pattern` that is an anchor in EVERY text that holds
/// the pattern, wherever it starts (HYBRID and WORD_CJK), or `None`. Sound, not complete. A pattern that
/// holds 0xFF has none, as in onix_v2.c (no turn holds such a pattern).
pub fn guaranteed_anchor(pattern: &[u8]) -> Option<usize> {
    if pattern.contains(&super::format::SENTINEL) {
        return None;
    }
    (0..pattern.len()).find(|&b| is_guaranteed(pattern, b))
}

/// Every position of `pattern` that is an anchor in every text that holds it, ascending; the first is
/// `guaranteed_anchor`. Each one alone gives a complete one-probe plan (layout page section 13.3).
pub(crate) fn guaranteed_positions(pattern: &[u8]) -> impl Iterator<Item = usize> + '_ {
    let clean = !pattern.contains(&super::format::SENTINEL);
    (0..pattern.len()).filter(move |&b| clean && is_guaranteed(pattern, b))
}

fn is_guaranteed(pattern: &[u8], b: usize) -> bool {
    if is_continuation(pattern[b]) {
        return false;
    }
    // ASCII, or a well-formed multi-byte unit that ends inside the pattern.
    let (n, well_formed) = unit_len(pattern, b);
    if !well_formed {
        return false;
    }
    match class_of(code_point(pattern, b, n)) {
        Class::Cjk => true,
        Class::Separator => false,
        Class::Word => {
            if b == 0 {
                return false;
            }
            let before = pattern[b - 1];
            if before < 0x80 {
                return class_of(u32::from(before)) == Class::Separator;
            }
            if !is_continuation(before) {
                return false;
            }
            // The unit that ends at b - 1 must start inside the pattern and be well formed.
            let mut j = b - 1;
            while j > 0 && is_continuation(pattern[j]) && b - j < 4 {
                j -= 1;
            }
            if is_continuation(pattern[j]) {
                return false;
            }
            let (len, ok) = unit_len(pattern, j);
            ok && j + len == b && class_of(code_point(pattern, j, len)) != Class::Word
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchors(rule: u32, stride: u32, turn: &[u8]) -> Vec<u32> {
        let mut out = Vec::new();
        scan_anchors(rule, stride, turn, &mut out);
        out
    }

    #[test]
    fn hybrid_holds_an_anchor_in_every_stride_bytes() {
        let turn = "The quick brown fox, 日本語のテキスト and aaaaaaaaaaaaaaaaaaaaaaaa \u{1F642} end".as_bytes();
        for stride in 1..=16u32 {
            let found = anchors(RULE_HYBRID, stride, turn);
            assert_eq!(found[0], 0);
            for pair in found.windows(2) {
                assert!(pair[1] > pair[0] && pair[1] - pair[0] <= stride, "stride {stride}: {pair:?}");
            }
            assert!(turn.len() as u32 - found[found.len() - 1] <= stride);
        }
    }

    #[test]
    fn unbroken_cjk_gets_one_anchor_a_code_point() {
        let turn = "日本語アンカー検証".as_bytes();
        assert_eq!(anchors(RULE_HYBRID, 3, turn), (0..turn.len() as u32).step_by(3).collect::<Vec<_>>());
        assert_eq!(anchors(RULE_WORD_CJK, 3, turn), anchors(RULE_HYBRID, 3, turn));
    }

    #[test]
    fn word_starts_are_boundaries() {
        assert_eq!(anchors(RULE_WORD_CJK, 3, b"ab cd  e"), vec![0, 3, 7]);
        assert_eq!(anchors(RULE_HYBRID, 3, b"abcdefgh ij"), vec![0, 3, 6, 9]);
        assert_eq!(anchors(RULE_STRIDE_K, 4, b"abcdefghi"), vec![0, 4, 8]);
        assert!(anchors(RULE_HYBRID, 3, b"").is_empty());
    }

    #[test]
    fn guaranteed_anchor_of_a_pattern() {
        assert_eq!(guaranteed_anchor(b"abc def"), Some(4)); // "d" after a separator
        assert_eq!(guaranteed_anchor(b"abcdef"), None); // may continue a word
        assert_eq!(guaranteed_anchor(" x".as_bytes()), Some(1));
        assert_eq!(guaranteed_anchor("検証".as_bytes()), Some(0)); // a CJK code point is always an anchor
        assert_eq!(guaranteed_anchor(&"検証".as_bytes()[1..]), Some(2)); // cut first unit, then a whole one
        assert_eq!(guaranteed_anchor("語x".as_bytes()), Some(0));
        assert_eq!(guaranteed_anchor(&"語x".as_bytes()[1..]), None); // the unit before "x" starts outside
    }

    /// The guaranteed anchor of a pattern is an anchor in every text that holds it.
    #[test]
    fn guaranteed_anchor_is_sound_on_random_contexts() {
        let alphabet: [&[u8]; 12] = [b"a", b"Z", b"7", b" ", b"_", b"-", "日".as_bytes(), "ア".as_bytes(),
            "é".as_bytes(), "\u{3000}".as_bytes(), "\u{1F642}".as_bytes(), b"\x80"];
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        for _ in 0..4000 {
            let mut text = Vec::new();
            for _ in 0..1 + next(12) {
                text.extend_from_slice(alphabet[next(alphabet.len())]);
            }
            let start = next(text.len());
            let end = start + 1 + next(text.len() - start);
            let pattern = &text[start..end];
            let Some(b) = guaranteed_anchor(pattern) else { continue };
            for stride in [1u32, 3, 16] {
                for rule in [RULE_HYBRID, RULE_WORD_CJK] {
                    let found = anchors(rule, stride, &text);
                    assert!(found.contains(&((start + b) as u32)),
                        "rule {rule} stride {stride} text {text:?} pattern {pattern:?} b {b}");
                }
            }
        }
    }
}
