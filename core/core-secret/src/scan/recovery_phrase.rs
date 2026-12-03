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

/// The letters of one run as the finder keeps them: its length, its first and its last eight letters.
#[derive(Default)]
struct Run {
    len: usize,
    first: [u8; MAX_LIST_WORD_LEN],
    last: [u8; MAX_LIST_WORD_LEN],
}

impl Run {
    fn push(&mut self, letter: u8) {
        if self.len < MAX_LIST_WORD_LEN {
            self.first[self.len] = letter;
        }
        self.last.copy_within(1.., 0);
        self.last[MAX_LIST_WORD_LEN - 1] = letter;
        self.len += 1;
    }
    /// The run's list words of `k` letters for `k` from 3 to 8: `at_start` its first `k`, else its last `k`.
    fn edge_words(&self, at_start: bool) -> impl Iterator<Item = u16> + '_ {
        (3..=MAX_LIST_WORD_LEN.min(self.len.saturating_sub(1))).filter_map(move |k| {
            let word = if at_start { &self.first[..k] } else { &self.last[MAX_LIST_WORD_LEN - k..] };
            list_word_index(std::str::from_utf8(word).ok()?)
        })
    }
}

/// The framing-blind finder (the reading of c-gate-18b, HIGH and MED 1): whether `bytes` hold a recovery phrase,
/// whatever framing stands around and between its words, read in one pass, each byte once. A word is a maximal run
/// of ASCII lowercase letters; two words are neighbours when 1 to 3 other bytes stand between them (a blank, a
/// length byte of any width, `","`); a phrase is 12, 15, 18, 21 or 24 neighbouring list words whose checksum holds.
/// The phrase's first word may stand at the END of its run and its last word at the START of its run, so a letter
/// glued to the phrase's outer edge (a length byte, the field before or after it) hides nothing. Nothing else is
/// read: no segment, no framing, no position.
pub(super) fn phrase_in_bytes(bytes: impl IntoIterator<Item = u8>) -> bool {
    // The list words of whole runs since the last break, and words at a run's end that may head a phrase before
    // `chain[at..]`.
    let (mut chain, mut heads): (Vec<u16>, Vec<(usize, u16)>) = (Vec::new(), Vec::new());
    let (mut run, mut gap) = (Run::default(), usize::MAX);
    for byte in bytes.into_iter().chain(std::iter::once(b' ')) {
        if byte.is_ascii_lowercase() {
            run.push(byte);
            continue;
        }
        if run.len > 0 {
            if gap > 3 {
                chain.clear();
                heads.clear();
            }
            let whole = (run.len <= MAX_LIST_WORD_LEN).then(|| std::str::from_utf8(&run.first[..run.len]).ok().and_then(list_word_index)).flatten();
            for end in whole.into_iter().chain(run.edge_words(true)) {
                let tail = |from: usize| chain[from..].iter().copied().chain(std::iter::once(end));
                let from_chain = PHRASE_WORDS.iter().filter_map(|len| chain.len().checked_sub(len - 1)).map(|from| tail(from).collect::<Vec<_>>());
                let from_heads = heads.iter().filter(|(at, _)| PHRASE_WORDS.contains(&(chain.len() - at + 2))).map(|&(at, head)| std::iter::once(head).chain(tail(at)).collect());
                if from_chain.chain(from_heads).any(|words: Vec<u16>| phrase(&words)) {
                    return true;
                }
            }
            match whole {
                Some(word) => chain.push(word),
                None => {
                    chain.clear();
                    heads.clear();
                }
            }
            heads.extend(run.edge_words(false).map(|head| (chain.len(), head)));
            heads.retain(|(at, _)| chain.len() - at < PHRASE_WORDS[4] - 1);
            (run, gap) = (Run::default(), 0);
        }
        gap = gap.saturating_add(1);
    }
    false
}

/// The phrase of `entropy` by BIP39: the entropy, then the first bits of its SHA-256, read eleven bits a word. For
/// the tests of the scan, which make each phrase they need so that none stands in their text.
#[cfg(test)]
pub(crate) fn phrase_of(entropy: &[u8]) -> String {
    let check = Sha256::digest(entropy);
    let bits = entropy.len() * 8 + entropy.len() / 4;
    let bit = |i: usize| {
        let byte = if i < entropy.len() * 8 { entropy[i / 8] } else { check[(i - entropy.len() * 8) / 8] };
        usize::from(byte >> (7 - i % 8) & 1)
    };
    (0..bits / 11).map(|w| WORDS[(0..11).fold(0, |n, b| n << 1 | bit(w * 11 + b))]).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(core_base::hex::encode(&digest), "2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda");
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
