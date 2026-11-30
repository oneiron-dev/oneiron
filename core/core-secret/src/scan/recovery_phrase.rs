//! A wallet's recovery phrase in a write (BIP39, the English list).
// PORTED FROM crates/oneiron/src/batch/secret_scan/shapes.rs (`mnemonic`, `segment_break`,
// `list_word_index`, `phrase`) and shapes/phrase_run.rs: the rule is kept, the stream around it is
// not (a write reaches the scan whole).
//
// The rule: an exact count of list words (12, 15, 18, 21 or 24) whose last word carries a valid
// BIP39 checksum, standing as its own segment. Text splits into segments at line breaks, clause and
// sentence stops, commas, quotes, brackets and `=`. A phrase is one segment of only list words
// (`words: a b c ...`, a quoted value), or a run of one-word segments (`1. a` `2. b` ..., `a, b,
// c`, a JSON array), where a segment of only digits (a number of a list) does not break the run
// and one more list word on either edge is a label. A run of list words inside a sentence is prose,
// and a run with a wrong checksum is no wallet.

use super::wordlist::WORDS;
use sha2::{Digest, Sha256};

/// BIP39 phrase lengths: 128 to 256 bits of entropy in 32-bit steps.
const PHRASE_WORDS: [usize; 5] = [12, 15, 18, 21, 24];
/// The longest word on the BIP39 English list.
const MAX_LIST_WORD_LEN: usize = 8;

fn segment_break(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | ':' | ';' | ',' | '.' | '!' | '?' | '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '=' | '|')
}

fn list_word_index(word: &str) -> Option<u16> {
    if word.len() > MAX_LIST_WORD_LEN {
        return None;
    }
    let lower = word.to_ascii_lowercase();
    WORDS.binary_search(&lower.as_str()).ok().and_then(|index| u16::try_from(index).ok())
}

/// The list is the BIP39 English list in its canonical (sorted) order, so a word's position is its
/// 11-bit index. The phrase packs ENT entropy bits and ENT/32 checksum bits; the checksum is the
/// head of SHA-256(entropy).
fn phrase(indices: &[u16]) -> bool {
    if !PHRASE_WORDS.contains(&indices.len()) {
        return false;
    }
    let total_bits = indices.len() * 11;
    let checksum_bits = total_bits / 33;
    let entropy_bytes = (total_bits - checksum_bits) / 8;
    let mut packed = vec![0_u8; total_bits.div_ceil(8)];
    for (position, &index) in indices.iter().enumerate() {
        for bit in 0..11 {
            if (index >> (10 - bit)) & 1 == 1 {
                let at = position * 11 + bit;
                packed[at / 8] |= 0x80 >> (at % 8);
            }
        }
    }
    let digest = Sha256::digest(&packed[..entropy_bytes]);
    let shift = 8 - checksum_bits;
    let holds = packed[entropy_bytes] >> shift == digest[0] >> shift;
    crate::envelope::wipe_vec(&mut packed);
    holds
}

/// One word of a segment: its list index and its byte span.
type Word = (u16, usize, usize);

/// One segment: its words when every word is a list word and nothing but blanks stands between
/// them; `None` when it holds anything else. `numbering` marks a segment of digits and blanks only.
struct Segment {
    words: Option<Vec<Word>>,
    numbering: bool,
}

fn segment(text: &str, start: usize) -> Segment {
    let mut words = Vec::new();
    let (mut pure, mut digits) = (true, false);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_alphabetic() {
            let from = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            match list_word_index(&text[from..i]) {
                Some(index) => words.push((index, start + from, start + i)),
                None => pure = false,
            }
            continue;
        }
        if b.is_ascii_digit() {
            digits = true;
        } else if !matches!(b, b' ' | b'\t') {
            pure = false;
        }
        i += 1;
    }
    let numbering = digits && pure && words.is_empty();
    Segment { words: (pure && !digits).then_some(words), numbering }
}

/// The span of the first phrase-long window of `words` that is a phrase.
fn phrase_in(words: &[Word]) -> Option<(usize, usize)> {
    for len in PHRASE_WORDS.iter().rev() {
        for window in words.windows(*len) {
            let indices: Vec<u16> = window.iter().map(|w| w.0).collect();
            if phrase(&indices) {
                return Some((window[0].1, window[len - 1].2));
            }
        }
    }
    None
}

/// Every recovery phrase of `text`, as byte spans, in order.
pub(super) fn recovery_phrases(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    // A run of one-word segments: its words, in order.
    let mut run: Vec<Word> = Vec::new();
    let close_run = |run: &mut Vec<Word>, out: &mut Vec<(usize, usize)>| {
        if run.len() >= PHRASE_WORDS[0] && run.len() <= PHRASE_WORDS[4] + 2 {
            out.extend(phrase_in(run));
        }
        run.clear();
    };
    let mut start = 0;
    for (at, ch) in text.char_indices().chain(std::iter::once((text.len(), '\n'))) {
        if !segment_break(ch) {
            continue;
        }
        let seg = segment(&text[start..at], start);
        start = at + ch.len_utf8();
        match seg.words {
            // A segment of only list words, a phrase's length: a phrase standing alone.
            Some(words) if words.len() > 1 => {
                close_run(&mut run, &mut out);
                if PHRASE_WORDS.contains(&words.len()) && phrase(&words.iter().map(|w| w.0).collect::<Vec<_>>()) {
                    out.push((words[0].1, words[words.len() - 1].2));
                }
            }
            Some(words) if words.len() == 1 => run.push(words[0]),
            // Blanks or a number between the words of a run: the run goes on.
            Some(_) => {}
            None if seg.numbering => {}
            None => close_run(&mut run, &mut out),
        }
    }
    close_run(&mut run, &mut out);
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phrase of `entropy` by BIP39: the entropy, then the first bits of its SHA-256, read
    /// eleven bits a word.
    fn phrase_of(entropy: &[u8]) -> String {
        let check = Sha256::digest(entropy);
        let bits = entropy.len() * 8 + entropy.len() / 4;
        let bit = |i: usize| {
            let byte = if i < entropy.len() * 8 { entropy[i / 8] } else { check[(i - entropy.len() * 8) / 8] };
            usize::from(byte >> (7 - i % 8) & 1)
        };
        (0..bits / 11).map(|w| WORDS[(0..11).fold(0, |n, b| n << 1 | bit(w * 11 + b))]).collect::<Vec<_>>().join(" ")
    }

    /// BIP39's public reference vectors (entropy all zero bits, all one bits), made here from their
    /// entropy: test data, no wallet.
    fn vector_12() -> String {
        phrase_of(&[0; 16])
    }
    fn vector_24() -> String {
        phrase_of(&[0xff; 32])
    }

    fn found(text: &str) -> Vec<&str> {
        recovery_phrases(text).into_iter().map(|(s, e)| &text[s..e]).collect()
    }

    #[test]
    fn the_word_list_is_the_bip39_english_list_in_its_order() {
        assert_eq!(WORDS.len(), 2048);
        assert!(WORDS.windows(2).all(|w| w[0] < w[1]), "sorted, so a position is an index");
        assert_eq!((list_word_index("abandon"), list_word_index("zoo"), list_word_index("Zoo")), (Some(0), Some(2047), Some(2047)));
        // The SHA-256 of the list as BIP39 publishes it (english.txt, one word a line).
        let digest = Sha256::digest(WORDS.iter().flat_map(|w| [w.as_bytes(), b"\n"]).flatten().copied().collect::<Vec<u8>>());
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda");
    }

    /// SC3: the same phrase in every layout the old rule read; SC1: its span, to be lifted.
    #[test]
    fn a_recovery_phrase_is_found_in_every_layout_and_prose_or_a_wrong_checksum_is_not() {
        let (v12, v24) = (vector_12(), vector_24());
        assert_eq!(found(&v12), [v12.as_str()]);
        assert_eq!(found(&format!("seed: {v24}\n")), [v24.as_str()]);
        let words: Vec<&str> = v12.split(' ').collect();
        let json = format!("[\"{}\"]", words.join("\", \""));
        assert_eq!(found(&json), [&json[2..json.len() - 2]], "a JSON array");
        let numbered: String = words.iter().enumerate().map(|(i, w)| format!("{}. {w}\n", i + 1)).collect();
        assert_eq!(found(&numbered).len(), 1, "a numbered list");
        assert_eq!(found(&format!("seed, {}", words.join(", "))), [words.join(", ")], "a list word as a label on the edge of a run");
        // Prose, a wrong checksum, a phrase too short: nothing.
        assert!(found(&format!("I said {v12} to them")).is_empty(), "a run inside a sentence is prose");
        assert!(found(&v12.replace("about", "abandon")).is_empty(), "a wrong checksum is no wallet");
        assert!(found(&words[..11].join(" ")).is_empty());
    }
}
