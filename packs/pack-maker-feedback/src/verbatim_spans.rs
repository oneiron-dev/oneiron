// PORTED FROM crates/oneiron/src/failure_signals/verbatim.rs @ fc850abbb26
//! The verbatim-span check (FIX6): an invented example shares no run of words with the real talk it was drawn
//! from. Text is NFKC-folded and lowercased and split at every character that is not a letter or digit, so case,
//! punctuation and spacing cannot hide a copied run. Thai, Lao, Khmer and Myanmar are split at ICU word
//! boundaries. A CJK, kana or hangul character is a word of its own and weighs half a word.
//!
//! The two bounds are the Settings `feedback.example.span_words` (default 5) and `feedback.example.line_words`
//! (default 3); the caller passes their values.

use std::collections::{BTreeSet, HashMap, HashSet};

use icu_segmenter::WordSegmenter;
use icu_segmenter::options::WordBreakInvariantOptions;
use unicode_normalization::UnicodeNormalization;
use unicode_script::{Script, UnicodeScript};

/// Default of `feedback.example.span_words`: a run of this many words shared with any source withholds the example.
pub const DEFAULT_SPAN_WORDS: usize = 5;
/// Default of `feedback.example.line_words`: a source line at least this many words long withholds the example
/// when it appears whole in it, though shorter than a span.
pub const DEFAULT_LINE_WORDS: usize = 3;
/// Ceiling on either bound: a larger value would make the check weaker than any useful setting and its windows long.
pub const MAX_BOUND_WORDS: usize = 64;
/// Ceiling on the example's bytes.
pub const MAX_EXAMPLE_BYTES: usize = 256 * 1024;
/// Ceiling on the bytes of all sources together.
pub const MAX_SOURCE_BYTES: usize = 1024 * 1024;

/// Weights in half words, so a CJK character can weigh half a word.
const WORD: usize = 2;
const CHAR: usize = 1;

type Word = (String, usize);

/// Why the check could not run. The caller withholds the example.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerbatimCheckRefused {
    /// A bound is 0 or above [`MAX_BOUND_WORDS`].
    BoundOutOfRange,
    /// The example is over [`MAX_EXAMPLE_BYTES`] or the sources over [`MAX_SOURCE_BYTES`].
    InputTooLarge,
}

/// Every span of `example` that copies one of `sources` (OF-380 L1): each shortest run of `span_words` words'
/// weight it shares with one, and each line of one at least `line_words` words long that it holds whole, spelled
/// as its folded words. Empty when it copies none.
pub fn verbatim_spans(
    sources: &[&str],
    example: &str,
    span_words: usize,
    line_words: usize,
) -> Result<BTreeSet<String>, VerbatimCheckRefused> {
    if !(1..=MAX_BOUND_WORDS).contains(&span_words) || !(1..=MAX_BOUND_WORDS).contains(&line_words) {
        return Err(VerbatimCheckRefused::BoundOutOfRange);
    }
    let source_bytes = sources.iter().try_fold(0usize, |sum, s| sum.checked_add(s.len()));
    if example.len() > MAX_EXAMPLE_BYTES || source_bytes.is_none_or(|n| n > MAX_SOURCE_BYTES) {
        return Err(VerbatimCheckRefused::InputTooLarge);
    }
    let target = words(example);
    let span = span_words * WORD;
    // Every shared run at least `span` long starts with the same shortest window of that weight on both sides, so
    // comparing those windows finds every such run.
    let seen: HashSet<&[Word]> = windows(&target, span).collect();
    let mut copied = BTreeSet::new();
    let mut whole_lines = WholeLines::new(&target);
    for source in sources {
        let source_words = words(source);
        for window in windows(&source_words, span) {
            if seen.contains(window) {
                copied.insert(spell(window));
            }
        }
        for line in source.lines() {
            let line = words(line);
            let weight: usize = line.iter().map(|(_, weight)| weight).sum();
            if weight >= line_words * WORD && whole_lines.holds(&line) {
                copied.insert(spell(&line));
            }
        }
    }
    Ok(copied)
}

/// "Does the example hold this run of words whole?", in time linear in the example for each distinct run length
/// (the old check compared the run at every start, which is quadratic). Words are numbered; the windows of one
/// length are kept as polynomial hashes modulo 2^61 - 1. Equal runs always hash equal, so a copied line is never
/// missed; a collision can only withhold an example that copied nothing, the safe side.
struct WholeLines<'a> {
    ids: HashMap<&'a str, u64>,
    target: Vec<u64>,
    by_length: HashMap<usize, HashSet<u64>>,
}

const MODULUS: u64 = (1 << 61) - 1;
const BASE: u64 = 1_000_003;

fn mul_mod(a: u64, b: u64) -> u64 {
    let product = u128::from(a) * u128::from(b);
    let folded = (product & u128::from(MODULUS)) + (product >> 61);
    let folded = u64::try_from(folded).unwrap_or(u64::MAX);
    if folded >= MODULUS { folded - MODULUS } else { folded }
}

fn add_mod(a: u64, b: u64) -> u64 {
    let sum = a + b;
    if sum >= MODULUS { sum - MODULUS } else { sum }
}

impl<'a> WholeLines<'a> {
    fn new(target: &'a [Word]) -> Self {
        let mut ids = HashMap::new();
        let mut numbered = Vec::with_capacity(target.len());
        for (word, _) in target {
            let next = ids.len() as u64 + 1;
            numbered.push(*ids.entry(word.as_str()).or_insert(next));
        }
        Self { ids, target: numbered, by_length: HashMap::new() }
    }

    fn holds(&mut self, line: &[Word]) -> bool {
        if line.is_empty() || line.len() > self.target.len() {
            return line.is_empty();
        }
        let mut hash = 0;
        for (word, _) in line {
            let Some(id) = self.ids.get(word.as_str()) else {
                return false;
            };
            hash = add_mod(mul_mod(hash, BASE), *id);
        }
        let target = &self.target;
        self.by_length.entry(line.len()).or_insert_with(|| window_hashes(target, line.len())).contains(&hash)
    }
}

fn window_hashes(ids: &[u64], len: usize) -> HashSet<u64> {
    let top = (1..len).fold(1, |power, _| mul_mod(power, BASE));
    let mut hashes = HashSet::with_capacity(ids.len());
    let mut hash = 0;
    for (end, id) in ids.iter().enumerate() {
        if end >= len {
            hash = add_mod(hash, MODULUS - mul_mod(ids[end - len], top));
        }
        hash = add_mod(mul_mod(hash, BASE), *id);
        if end + 1 >= len {
            hashes.insert(hash);
        }
    }
    hashes
}

/// A run of words as one text, a space between each two.
fn spell(run: &[Word]) -> String {
    run.iter().map(|(word, _)| word.as_str()).collect::<Vec<_>>().join(" ")
}

/// The shortest run from each start that weighs at least `span`.
fn windows(words: &[Word], span: usize) -> impl Iterator<Item = &[Word]> {
    (0..words.len()).map_while(move |start| {
        let mut weight = 0;
        for (end, (_, w)) in words[start..].iter().enumerate() {
            weight += w;
            if weight >= span {
                return Some(&words[start..=start + end]);
            }
        }
        None
    })
}

fn words(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut dictionary_run = String::new();
    for ch in text.nfkc().flat_map(char::to_lowercase) {
        let script = ch.script();
        if matches!(script, Script::Thai | Script::Lao | Script::Khmer | Script::Myanmar)
            || (script == Script::Inherited && !dictionary_run.is_empty())
        {
            flush(&mut word, &mut out);
            dictionary_run.push(ch);
            continue;
        }
        flush_dictionary(&mut dictionary_run, &mut out);
        if is_cjk(ch) {
            flush(&mut word, &mut out);
            out.push((ch.to_string(), CHAR));
        } else if ch.is_alphanumeric() {
            word.push(ch);
        } else {
            flush(&mut word, &mut out);
        }
    }
    flush_dictionary(&mut dictionary_run, &mut out);
    flush(&mut word, &mut out);
    out
}

/// A run of Thai, Lao, Khmer or Myanmar split at ICU word boundaries; each word-like segment weighs a word.
fn flush_dictionary(run: &mut String, out: &mut Vec<Word>) {
    if run.is_empty() {
        return;
    }
    let segmenter = WordSegmenter::new_auto(WordBreakInvariantOptions::default());
    let mut breaks = segmenter.segment_str(run).iter_with_word_type();
    if let Some((mut start, _)) = breaks.next() {
        for (end, word_type) in breaks {
            if word_type.is_word_like() {
                out.push((run[start..end].to_lowercase(), WORD));
            }
            start = end;
        }
    }
    run.clear();
}

fn flush(word: &mut String, out: &mut Vec<Word>) {
    if !word.is_empty() {
        out.push((std::mem::take(word), WORD));
    }
}

fn is_cjk(ch: char) -> bool {
    matches!(
        u32::from(ch),
        0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFF66..=0xFF9F
            | 0x20000..=0x2FA1F
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn spans(sources: &[&str], example: &str) -> BTreeSet<String> {
        verbatim_spans(sources, example, DEFAULT_SPAN_WORDS, DEFAULT_LINE_WORDS).expect("in range")
    }

    #[test]
    fn a_shared_run_of_five_words_is_found_whatever_its_case_and_punctuation() {
        let found = spans(&["We met at the Old Harbour Inn on Friday."], "so: we MET, at the old harbour; again");
        assert_eq!(found, BTreeSet::from(["we met at the old".to_owned(), "met at the old harbour".to_owned()]));
    }

    #[test]
    fn four_shared_words_are_not_a_span() {
        assert!(spans(&["alpha beta gamma delta epsilon"], "zeta beta gamma delta epsilon eta").is_empty());
        assert!(spans(&["alpha beta gamma delta"], "beta gamma delta omega").is_empty());
    }

    #[test]
    fn a_whole_line_of_three_words_is_found_though_shorter_than_a_span() {
        let found = spans(&["first line here\nred green blue\n"], "the colours were red green blue today");
        assert_eq!(found, BTreeSet::from(["red green blue".to_owned()]));
        assert!(spans(&["red green\n"], "red green blue").is_empty(), "a line of two words is under the bound");
    }

    #[test]
    fn a_cjk_character_weighs_half_a_word() {
        // Ten characters weigh five words: a shared run of ten is a span, a run of nine is not.
        assert_eq!(spans(&["今日は東京で会議があります"], "明日今日は東京で会議があ").len(), 1);
        assert!(spans(&["今日は東京で会議があります"], "今日は東京で会議が").is_empty());
    }

    #[test]
    fn thai_is_split_at_word_boundaries_so_a_copied_phrase_inside_a_longer_run_is_found() {
        let source = "ผมจะไปตลาดพรุ่งนี้เช้ากับเพื่อนของผม";
        let example = "วันนี้ผมจะไปตลาดพรุ่งนี้เช้ากับเพื่อน";
        assert!(!spans(&[source], example).is_empty());
    }

    #[test]
    fn nfkc_folding_cannot_hide_a_copy() {
        assert!(!spans(&["ｆｕｌｌｗｉｄｔｈ letters hide nothing here"], "fullwidth letters hide nothing here").is_empty());
    }

    #[test]
    fn bounds_and_sizes_have_ceilings() {
        assert_eq!(verbatim_spans(&["a"], "a", 0, 3), Err(VerbatimCheckRefused::BoundOutOfRange));
        assert_eq!(verbatim_spans(&["a"], "a", 5, MAX_BOUND_WORDS + 1), Err(VerbatimCheckRefused::BoundOutOfRange));
        let big = "word ".repeat(MAX_EXAMPLE_BYTES / 5 + 1);
        assert_eq!(verbatim_spans(&["a"], &big, 5, 3), Err(VerbatimCheckRefused::InputTooLarge));
        assert_eq!(verbatim_spans(&[&big, &big, &big, &big, &big], "a", 5, 3), Err(VerbatimCheckRefused::InputTooLarge));
    }

    #[test]
    fn a_smaller_span_setting_is_stricter() {
        let strict = verbatim_spans(&["one two three"], "x one two three y", 3, 3).expect("in range");
        assert!(!strict.is_empty());
        let loose = verbatim_spans(&["one two three"], "x one two three y", 5, 4).expect("in range");
        assert!(loose.is_empty());
    }

    proptest! {
        /// The hashed whole-line test agrees with the old scan at every start.
        #[test]
        fn whole_line_test_agrees_with_the_plain_scan(
            target in proptest::collection::vec(0u8..4, 0..40),
            line in proptest::collection::vec(0u8..4, 1..6),
        ) {
            let as_words = |v: &[u8]| v.iter().map(|n| (format!("w{n}"), WORD)).collect::<Vec<Word>>();
            let (target, line) = (as_words(&target), as_words(&line));
            let plain = target.windows(line.len()).any(|run| run == line.as_slice());
            prop_assert_eq!(WholeLines::new(&target).holds(&line), plain);
        }

        /// Text copied whole into an example, with words around it, is always found.
        #[test]
        fn a_copied_run_is_always_found(
            copied in proptest::collection::vec("[a-z]{1,8}", 5..12),
            before in proptest::collection::vec("[A-Z]{9}", 0..3),
        ) {
            let source = copied.join(" ");
            let example = format!("{} {source} tail", before.join(" "));
            prop_assert!(!spans(&[&source], &example).is_empty());
        }
    }
}
