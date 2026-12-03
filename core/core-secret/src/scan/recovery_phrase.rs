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
// and one more list word on one edge is a label; a longer run is a list, not a phrase. A run of
// list words inside a sentence is prose, and a run with a wrong checksum is no wallet.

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

/// The windows of a run of `len` list words that are read, as (first word, words): a phrase that starts at the run's
/// first word or ends at its last word, with at most one more list word (a label) at its other edge. A longer run is
/// a list, not a phrase: no window inside it is read (the reading of c-gate-18c, MED: false refusals of lists).
fn edge_windows(len: usize) -> impl Iterator<Item = (usize, usize)> {
    PHRASE_WORDS.into_iter().rev().filter(move |&p| len == p || len == p + 1).flat_map(move |p| std::iter::once((0, p)).chain((len > p).then_some((1, p))))
}

/// The span of the first window of `words` by [`edge_windows`] that is a phrase.
fn phrase_in(words: &[Word]) -> Option<(usize, usize)> {
    edge_windows(words.len()).map(|(at, len)| &words[at..at + len]).find(|window| phrase(&window.iter().map(|w| w.0).collect::<Vec<_>>())).map(|window| (window[0].1, window[window.len() - 1].2))
}

/// Every recovery phrase of `text`, as byte spans, in order.
pub(super) fn recovery_phrases(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    // A run of one-word segments: its words, in order.
    let mut run: Vec<Word> = Vec::new();
    let close_run = |run: &mut Vec<Word>, out: &mut Vec<(usize, usize)>| {
        out.extend(phrase_in(run));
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

/// Whether a framed text holds a recovery phrase standing on its own lines: [`recovery_phrases`] finds it, and on the
/// line where it starts nothing but one list word (a label), digits, blanks and punctuation stands before it, and on
/// the line where it ends nothing but those stands after it. A window cut out of a longer list by a byte that only
/// looks like a length (a letter inside the list) starts or ends inside a word that is no list word, so it is not
/// read as a phrase (the reading of c-gate-18c, MED).
pub(super) fn phrase_on_its_lines(text: &str) -> bool {
    let label_at_most = |part: &str| {
        let mut words = part.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty());
        words.next().is_none_or(|w| list_word_index(w).is_some()) && words.next().is_none()
    };
    recovery_phrases(text).into_iter().any(|(start, end)| label_at_most(text[..start].rsplit('\n').next().unwrap_or("")) && label_at_most(text[end..].split('\n').next().unwrap_or("")))
}

/// Every span of `stored` that a postcard length (a varint of 1 to 5 bytes) frames, that is UTF-8, and that can hold
/// a phrase: 11 or more bytes of whitespace or punctuation, and 10 or more list words whose letters end inside it (a
/// word cut by either edge of the span adds at most two), and whose length is no letter of a list word glued to the
/// span's first letters. Prefix counts make the first two tests one subtraction, so a body whose texts cannot hold a
/// phrase is read once (the reading of c-gate-18c, LOW: the cost of a clean body). It reads nothing but the bytes it
/// is handed.
pub(super) fn framed_texts(stored: &[u8]) -> impl Iterator<Item = &str> {
    let mut counts = vec![(0_u32, 0_u32); stored.len() + 1];
    let mut word_from = 0;
    for (at, &byte) in stored.iter().enumerate() {
        let (mut blanks, mut words) = counts[at];
        blanks += u32::from(byte.is_ascii_whitespace() || byte.is_ascii_punctuation());
        if !byte.is_ascii_alphabetic() {
            word_from = at + 1;
        } else if stored.get(at + 1).is_none_or(|next| !next.is_ascii_alphabetic()) {
            words += u32::from(std::str::from_utf8(&stored[word_from..=at]).ok().and_then(list_word_index).is_some());
        }
        counts[at + 1] = (blanks, words);
    }
    (0..stored.len()).filter_map(move |at| {
        let width = stored[at..].iter().take(5).position(|b| b & 0x80 == 0)? + 1;
        let len = stored[at..at + width].iter().rev().fold(0_u64, |n, b| n << 7 | u64::from(b & 0x7f));
        let from = at + width;
        let to = from.checked_add(usize::try_from(len).ok()?)?;
        let span = stored.get(from..to)?;
        let can_hold = counts[to].0 - counts[from].0 >= 11 && counts[to].1 - counts[from].1 >= 10;
        // A "length" that is a letter of a list word, read whole across the span's start, frames a piece of a text:
        // a list cut at one of its own letters, not a text a length frames.
        let back = stored[..from].iter().rev().take(MAX_LIST_WORD_LEN + 1).take_while(|b| b.is_ascii_alphabetic()).count();
        let ahead = stored[from..].iter().take(MAX_LIST_WORD_LEN + 1).take_while(|b| b.is_ascii_alphabetic()).count();
        let cut = || back > 0 && std::str::from_utf8(&stored[from - back..from + ahead]).ok().and_then(list_word_index).is_some();
        (can_hold && !cut()).then(|| std::str::from_utf8(span).ok()).flatten()
    })
}

/// The finder of a phrase kept as a list of its words, each a field of its own (the reading of c-gate-18c): whether
/// `bytes` hold a recovery phrase, read in one pass with bounded state. A word is a maximal run of ASCII letters of
/// either case; two words are neighbours when exactly ONE other byte stands between them (a blank, a length byte of
/// any value); a chain of neighbouring list words is read by the windows of [`edge_windows`]. One stray letter glued
/// to a chain's outer edge (a length byte that is a letter) is read past. It can NOT see words two or more bytes apart
/// (`", "`, numbered lines): those are texts, and a framed text is the text reader's ([`framed_texts`]).
pub(super) fn phrase_in_bytes(bytes: impl IntoIterator<Item = u8>) -> bool {
    // The chain holds at most a phrase, its label and one word more: a longer chain names nothing.
    let mut chain: Vec<u16> = Vec::new();
    let (mut run, mut len, mut gap) = ([0_u8; MAX_LIST_WORD_LEN + 1], 0_usize, usize::MAX);
    let closes = |chain: &mut Vec<u16>| {
        let named = edge_windows(chain.len()).any(|(at, n)| phrase(&chain[at..at + n]));
        chain.clear();
        named
    };
    let push = |chain: &mut Vec<u16>, word: u16| {
        if chain.len() <= PHRASE_WORDS[4] + 1 {
            chain.push(word);
        }
    };
    for byte in bytes.into_iter().chain(std::iter::once(b' ')) {
        if byte.is_ascii_alphabetic() {
            if let Some(slot) = run.get_mut(len) {
                *slot = byte.to_ascii_lowercase();
            }
            len += 1;
            continue;
        }
        if len > 0 {
            let word = |from: usize, to: usize| run.get(from..to).and_then(|w| std::str::from_utf8(w).ok()).and_then(list_word_index);
            if gap != 1 && closes(&mut chain) {
                return true;
            }
            match word(0, len) {
                Some(whole) => push(&mut chain, whole),
                None => {
                    // A stray letter after the chain's last word, then one before the next chain's first word.
                    if let Some(last) = word(0, len - 1) {
                        push(&mut chain, last);
                    }
                    if closes(&mut chain) {
                        return true;
                    }
                    if let Some(first) = word(1, len) {
                        push(&mut chain, first);
                    }
                }
            }
            (len, gap) = (0, 0);
        }
        gap = gap.saturating_add(1);
    }
    closes(&mut chain)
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
