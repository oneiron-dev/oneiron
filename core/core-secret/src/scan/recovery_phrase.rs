//! A wallet's recovery phrase in a write (BIP39, the English list).
// PORTED FROM crates/oneiron/src/batch/secret_scan/shapes.rs (`mnemonic`, `list_word_index`, `phrase`) in the old
// repository: the list and the checksum are kept; the reader is the one reader of c-gate-18e.
//
// THE CONTRACT (a guard, not a proof). One reader over bytes (a stored body as it is, and each decoded string):
// ASCII letter runs, case folded, are words; the bytes between two words are a GAP, whose class is its bytes with
// each run of ASCII digits read as one 0 and each byte that is neither printable ASCII nor a blank read as one
// framing byte; a gap of more than 6 bytes, or one that holds a non-ASCII letter, breaks. A UNIFORM RUN is a maximal
// sequence of list words whose gaps have one class. Its first word may carry letters before it (a length byte that
// is a letter, a field's last letters: the whole word and each list word that ends them), its last word letters
// after it (the whole word and each list word that starts them); the checksum chooses among those readings. A PHRASE is the whole
// run when its length is 12, 15, 18, 21 or 24 and the checksum holds, or a window of such a length at either end of
// the run that leaves at most 2 of its words outside. Not promised: a phrase cut in pieces across rows, encoded, or
// spelled with gaps of more than one class.

use super::wordlist::WORDS;
use sha2::{Digest, Sha256};

/// BIP39 phrase lengths: 128 to 256 bits of entropy in 32-bit steps.
const PHRASE_WORDS: [usize; 5] = [12, 15, 18, 21, 24];
/// The longest word on the BIP39 English list.
const MAX_LIST_WORD_LEN: usize = 8;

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

/// A gap longer than this breaks a run.
const MAX_GAP_BYTES: usize = 6;
/// A run longer than this holds no window of the contract (24 words and 2 outside).
const LONGEST_READ_RUN: usize = PHRASE_WORDS[4] + 2;

fn list_word_of(letters: &[u8]) -> Option<u16> {
    std::str::from_utf8(letters).ok().and_then(list_word_index)
}

/// One word: its span and its readings as a list word, each with the span it covers.
#[derive(Clone, Copy)]
struct Word {
    /// Its letters are a list word.
    whole: Option<u16>,
    /// As a run's first word: the whole word (and the list word after its first letter when that may be a length
    /// byte), or else each list word that ends its letters, the longest first. Filled from the front.
    first: Readings,
    /// As a run's last word: the whole word, or else each list word that starts its letters, the longest first.
    last: Readings,
}

/// The readings of a word at a run's edge, each a list word with the span it covers: one for each length of list
/// word, 3 to [`MAX_LIST_WORD_LEN`] letters.
type Readings = [Option<(u16, usize)>; MAX_LIST_WORD_LEN - 2];

/// The readings in `found`, packed from the front.
fn readings(found: impl Iterator<Item = (u16, usize)>) -> Readings {
    let mut out = [None; MAX_LIST_WORD_LEN - 2];
    out.iter_mut().zip(found).for_each(|(slot, reading)| *slot = Some(reading));
    out
}

/// The letters of the word being read: the first and the last [`MAX_LIST_WORD_LEN`], case folded.
#[derive(Default)]
struct Letters {
    start: usize,
    len: usize,
    head: [u8; MAX_LIST_WORD_LEN],
    tail: [u8; MAX_LIST_WORD_LEN],
}

impl Letters {
    fn push(&mut self, byte: u8, at: usize) {
        if self.len == 0 {
            self.start = at;
        }
        let lower = byte.to_ascii_lowercase();
        if let Some(slot) = self.head.get_mut(self.len) {
            *slot = lower;
        }
        self.tail.copy_within(1.., 0);
        self.tail[MAX_LIST_WORD_LEN - 1] = lower;
        self.len += 1;
    }

    fn word(&self, end: usize) -> Word {
        let kept = self.len.min(MAX_LIST_WORD_LEN);
        let (head, tail) = (&self.head[..kept], &self.tail[MAX_LIST_WORD_LEN - kept..]);
        let whole = (self.len <= MAX_LIST_WORD_LEN).then(|| list_word_of(head)).flatten();
        let ending = |k: usize| list_word_of(&tail[kept - k..]).map(|i| (i, end - k));
        // At either edge the whole word (when it is one) and each shorter list word that ends (first) or starts (last)
        // the letters, the longest first: at most six; the checksum chooses.
        let first = readings(whole.map(|i| (i, self.start)).into_iter().chain((3..=kept).rev().filter(|&k| whole.is_none() || k < kept).filter_map(ending)));
        let starting = |k: usize| list_word_of(&head[..k]).map(|i| (i, self.start + k));
        let last = readings(whole.map(|i| (i, end)).into_iter().chain((3..=kept).rev().filter(|&k| whole.is_none() || k < kept).filter_map(starting)));
        Word { whole, first, last }
    }
}

/// A byte of a gap as its class reads it: an ASCII digit as 0, printable ASCII and a blank as itself, any other byte
/// (a length, a tag of the stored form, a byte of a non-ASCII sign) as 0x00, framing.
fn framing(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => b'0',
        b'\t' | b'\n' | b'\r' | b' '..=b'~' => byte,
        _ => 0,
    }
}

/// A gap's class, or `None` when it breaks a run.
type Class = ([u8; MAX_GAP_BYTES], usize);

fn class_of(gap: &[u8], len: usize) -> Option<Class> {
    if len > MAX_GAP_BYTES {
        return None;
    }
    let mut class = ([0_u8; MAX_GAP_BYTES], 0);
    for (i, &byte) in gap[..len].iter().enumerate() {
        let letter = byte >= 0x80 && (2..=4).find_map(|k| gap[..len].get(i..i + k).and_then(|s| std::str::from_utf8(s).ok())).is_some_and(|s| s.chars().all(char::is_alphabetic));
        if letter {
            return None;
        }
        if byte.is_ascii_digit() && i > 0 && gap[i - 1].is_ascii_digit() {
            continue;
        }
        class.0[class.1] = framing(byte);
        class.1 += 1;
    }
    Some(class)
}

/// The uniform run being read.
#[derive(Default)]
struct Run {
    words: Vec<Word>,
    class: Option<Class>,
    /// It grew past [`LONGEST_READ_RUN`]: a list, no phrase.
    long: bool,
}

impl Run {
    fn push(&mut self, word: Word) {
        if self.words.len() >= LONGEST_READ_RUN {
            (self.long, self.words) = (true, Vec::new());
        }
        self.words.push(word);
    }

    /// Ends the run and adds its phrase to `out`: the whole run, or a window at one end that leaves at most 2 words.
    fn close(&mut self, out: &mut Vec<(usize, usize)>) {
        let (words, long) = (std::mem::take(&mut self.words), std::mem::take(&mut self.long));
        self.class = None;
        let n = words.len();
        for p in PHRASE_WORDS.into_iter().rev().filter(|&p| !long && p <= n && n - p <= 2) {
            for at in [0, n - p] {
                let (from, to) = (&words[at], &words[at + p - 1]);
                // A word inside the run reads as its whole word only.
                let whole_only = |word: &Word, edge: Readings| if word.whole.is_some() { readings(edge[0].into_iter()) } else { [None; MAX_LIST_WORD_LEN - 2] };
                let firsts = if at == 0 { from.first } else { whole_only(from, from.first) };
                let lasts = if at + p == n { to.last } else { whole_only(to, to.last) };
                let middle: Option<Vec<u16>> = words[at + 1..at + p - 1].iter().map(|w| w.whole).collect();
                let Some(middle) = middle else { continue };
                for ((first, start), (last, end)) in firsts.into_iter().flatten().flat_map(|f| lasts.into_iter().flatten().map(move |l| (f, l))) {
                    let indices: Vec<u16> = std::iter::once(first).chain(middle.iter().copied()).chain(std::iter::once(last)).collect();
                    if phrase(&indices) {
                        out.push((start, end));
                        return;
                    }
                }
            }
        }
    }
}

/// THE ONE READER: every recovery phrase of `bytes` by the contract (the head of this file), as byte spans, in order.
/// It takes each byte once and keeps a gap of at most 7 bytes, a word's first and last 8 letters and a run of at most
/// 26 words. It reads nothing but the bytes it is handed.
pub(super) fn phrase_spans(bytes: impl IntoIterator<Item = u8>) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let (mut run, mut letters) = (Run::default(), Letters::default());
    let (mut gap, mut gap_len) = ([0_u8; MAX_GAP_BYTES + 1], 0_usize);
    let mut at = 0;
    for byte in bytes.into_iter().chain(std::iter::once(b' ')) {
        if byte.is_ascii_alphabetic() {
            letters.push(byte, at);
        } else {
            if letters.len > 0 {
                let word = letters.word(at);
                let class = class_of(&gap, gap_len);
                let joins = word.last[0].is_some() && class.is_some();
                if joins && !run.words.is_empty() && run.class.is_none_or(|k| Some(k) == class) {
                    run.push(word);
                    run.class = class;
                } else {
                    // A word of another class starts a new run with the last word of this one.
                    let shared = run.words.last().copied().filter(|_| joins);
                    run.close(&mut out);
                    if let Some(shared) = shared {
                        run.words = vec![shared, word];
                        run.class = class;
                    } else if word.first[0].is_some() {
                        run.words.push(word);
                    }
                }
                // Letters after a list word end the run there; the list word ending them may start the next.
                if word.whole.is_none() && (run.words.len() > 1 || run.long) {
                    run.close(&mut out);
                    if word.first[0].is_some() {
                        run.words.push(word);
                    }
                }
                (letters, gap_len) = (Letters::default(), 0);
            }
            if let Some(slot) = gap.get_mut(gap_len) {
                *slot = byte;
            }
            gap_len += 1;
        }
        at += 1;
    }
    run.close(&mut out);
    out.sort_unstable();
    out
}

/// Every recovery phrase of `text`, as byte spans, in order: [`phrase_spans`] over its bytes.
pub(super) fn recovery_phrases(text: &str) -> Vec<(usize, usize)> {
    phrase_spans(text.bytes())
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
        // A run of exactly a phrase inside a sentence is named (the contract of c-gate-18e); a wrong checksum, a
        // phrase too short: nothing.
        assert_eq!(found(&format!("I said {v12} to them")), [v12.as_str()], "a uniform run of a phrase's length");
        assert!(found(&v12.replace("about", "abandon")).is_empty(), "a wrong checksum is no wallet");
        assert!(found(&words[..11].join(" ")).is_empty());
    }

    /// A letter that stands right after a phrase and makes its last word another word of the list hides nothing.
    #[test]
    fn a_phrase_is_named_also_where_a_letter_after_it_makes_a_longer_word() {
        let glued = (0..=u16::MAX)
            .map(|n| phrase_of(&n.to_be_bytes().repeat(8)))
            .find_map(|phrase| {
                let last = phrase.rsplit(' ').next()?;
                let longer = WORDS
                    .iter()
                    .find(|word| word.len() == last.len() + 1 && word.starts_with(last))?;
                Some(format!("{phrase}{}", &longer[last.len()..]))
            })
            .expect("one of these phrases ends so");
        assert_eq!(
            crate::scan::first_pattern_in(glued.as_bytes(), None),
            Some(crate::scan::RECOVERY_PHRASE)
        );
    }
}
