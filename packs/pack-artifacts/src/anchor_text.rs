// PORTED FROM crates/oneiron/src/anchored_annotation/anchor_text.rs @ fc850abbb26
//! How a span of words moves from one version of a text to the next, and where exact words stand in a text. Old
//! lines 305-477 (`remap_span`'s rule: `span_after_edits`, `words_survive`, `keeps_most_letters`, `words`,
//! `word_extent`, `inside_word`, `joins_word`), 683-707 (the byte range of a span) and 849-871 (`char_slice`,
//! `char_occurrences`); the plain-text file's own entry points are in [`text`].
//!
//! An edit inside the commented spot keeps the anchor; only deleting the spot detaches it, and a partial delete
//! shrinks the anchor to what remains. Rewriting the spot's words deletes it: a rewritten sentence detaches. Nothing
//! here reattaches on a guess (the old OF-368, the owner's ruling of 17 Oct 2026; ARCH-0075: no selection is
//! invented).
//!
//! Every diff goes through [`bounded_diff`]: the units it compares, over one carry, stay under
//! [`DIFF_UNITS_CEILING`], so the cost of a carry has a ceiling whatever the two texts hold (the old diff had none).

use std::collections::BTreeMap;
use std::hash::Hash;
use std::ops::Range;

use similar::{Algorithm, DiffTag, capture_diff_slices};

pub mod text;

/// The most units (lines, characters, words or letters) the diffs of one carry compare between the two texts'
/// common head and tail. A diff costs at most the square of what it compares, so a carry costs at most the square
/// of this ceiling.
pub const DIFF_UNITS_CEILING: usize = 16_384;

/// The longest word whose letters are compared with its replacement for a typo fix; a longer word replaced is
/// replaced.
pub const WORD_LETTERS_COMPARED_CEILING: usize = 1_024;

/// A span of characters `start..end` of a decoded text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharSpan {
    pub start: u64,
    pub end: u64,
}

/// Why a span was not carried across an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarryRefused {
    /// The two texts differ in more units than one carry compares ([`DIFF_UNITS_CEILING`]).
    OverDiffUnitsCeiling { ceiling: usize },
}

/// One step of a diff: its kind, its old range and its new range.
type Edit = (DiffTag, Range<usize>, Range<usize>);

/// The diff of `old` and `new`, charging what lies between their common head and tail to `budget`.
fn bounded_diff<T: Eq + Hash + Ord>(old: &[T], new: &[T], budget: &mut usize) -> Result<Vec<Edit>, CarryRefused> {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let units = old.len() + new.len() - 2 * (head + tail);
    *budget = budget.checked_sub(units).ok_or(CarryRefused::OverDiffUnitsCeiling { ceiling: DIFF_UNITS_CEILING })?;
    Ok(capture_diff_slices(Algorithm::Myers, old, new).iter().map(|op| op.as_tag_tuple()).collect())
}

/// Each distinct item of both runs as one number, so a diff compares numbers and not whole lines or words.
fn interned<T: Ord + ?Sized>(old: &[&T], new: &[&T]) -> (Vec<usize>, Vec<usize>) {
    let mut ids = BTreeMap::new();
    let mut id_of = |item| {
        let next = ids.len();
        *ids.entry(item).or_insert(next)
    };
    let old = old.iter().map(|item| id_of(*item)).collect();
    let new = new.iter().map(|item| id_of(*item)).collect();
    (old, new)
}

/// Moves the span `start..end` of `before` onto `after` across `edits`, a character diff of the two texts in order.
/// Boundaries inside one changed run move to its edges. Text inserted right at a boundary stays outside the span, and
/// text inserted inside it joins it. The span keeps its anchor while its words survive ([`words_survive`]): a partial
/// delete shrinks it and a small edit keeps it, but a span whose words were rewritten detaches, however many letters
/// the new words share with the old ones. `Ok(None)`: the span detaches.
fn span_after_edits(
    before: &[char],
    after: &[char],
    edits: &[Edit],
    start: usize,
    end: usize,
    budget: &mut usize,
) -> Result<Option<CharSpan>, CarryRefused> {
    let map = |at: usize, trailing: bool| {
        for (tag, old, new) in edits {
            if !trailing && *tag == DiffTag::Insert && old.start == at {
                continue;
            }
            if at <= old.start {
                return new.start;
            }
            if at < old.end {
                return if *tag == DiffTag::Equal {
                    new.start + at - old.start
                } else if trailing {
                    new.end
                } else {
                    new.start
                };
            }
        }
        after.len()
    };
    let (new_start, new_end) = (map(start, false), map(end, true));
    if new_start >= new_end {
        return Ok(None);
    }
    let survives = words_survive(
        before,
        after,
        word_extent(before, start..end),
        word_extent(after, new_start..new_end),
        budget,
    )?
    .unwrap_or_else(|| {
        edits.iter().any(|(tag, old, _)| *tag == DiffTag::Equal && old.start < end && start < old.end)
    });
    Ok(survives.then_some(CharSpan { start: new_start as u64, end: new_end as u64 }))
}

/// Whether a span's words survive an edit. `old` and `new` are the span before and after it, each widened to whole
/// words. Words are diffed as wholes, so a letter matched inside another word never keeps a span. A word counts as
/// kept when it is unchanged, or when it is replaced one for one by a word that keeps more than half of its letters
/// (a typo fix). A replaced run pairs its old and new words in order; an old word left without a partner is deleted
/// and a new one inserted, and a deleted or inserted word counts neither way. The span survives while its kept words
/// are at least as many as its replaced ones. `None` when the span holds no word: its characters decide.
fn words_survive(
    before: &[char],
    after: &[char],
    old: Range<usize>,
    new: Range<usize>,
    budget: &mut usize,
) -> Result<Option<bool>, CarryRefused> {
    let old_words: Vec<&[char]> = words(before, old).into_iter().map(|w| &before[w]).collect();
    if old_words.is_empty() {
        return Ok(None);
    }
    let new_words: Vec<&[char]> = words(after, new).into_iter().map(|w| &after[w]).collect();
    let (old_ids, new_ids) = interned(&old_words, &new_words);
    let (mut kept, mut replaced) = (0_usize, 0_usize);
    for (tag, was, now) in bounded_diff(&old_ids, &new_ids, budget)? {
        match tag {
            DiffTag::Equal => kept += was.len(),
            DiffTag::Delete | DiffTag::Insert => {}
            DiffTag::Replace => {
                for (word, new_word) in old_words[was].iter().zip(&new_words[now]) {
                    if keeps_most_letters(word, new_word, budget)? {
                        kept += 1;
                    } else {
                        replaced += 1;
                    }
                }
            }
        }
    }
    Ok(Some(kept > 0 && kept >= replaced))
}

/// Whether `new` keeps more than half of `old`'s letters, counted against the longer of the two words.
fn keeps_most_letters(old: &[char], new: &[char], budget: &mut usize) -> Result<bool, CarryRefused> {
    if old.len().max(new.len()) > WORD_LETTERS_COMPARED_CEILING {
        return Ok(false);
    }
    let shared: usize = bounded_diff(old, new, budget)?
        .iter()
        .filter(|(tag, ..)| *tag == DiffTag::Equal)
        .map(|(_, old, _)| old.len())
        .sum();
    Ok(2 * shared > old.len().max(new.len()))
}

/// The words in `text[range]`, as ranges: runs of letters and digits, with each CJK character a word of its own.
fn words(text: &[char], range: Range<usize>) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = range.start;
    while at < range.end {
        if joins_word(text[at]) {
            let from = at;
            while at < range.end && joins_word(text[at]) {
                at += 1;
            }
            out.push(from..at);
        } else {
            if text[at].is_alphanumeric() {
                out.push(at..at + 1);
            }
            at += 1;
        }
    }
    out
}

/// `range` widened to whole words of `text`.
fn word_extent(text: &[char], range: Range<usize>) -> Range<usize> {
    let (mut start, mut end) = (range.start, range.end);
    while inside_word(text, start) {
        start -= 1;
    }
    while inside_word(text, end) {
        end += 1;
    }
    start..end
}

/// Whether offset `at` falls between two letters of one word.
fn inside_word(text: &[char], at: usize) -> bool {
    at > 0 && at < text.len() && joins_word(text[at - 1]) && joins_word(text[at])
}

/// A letter or digit that runs on into its neighbours. Kana and CJK ideographs stand alone: those scripts put no
/// space between words.
fn joins_word(c: char) -> bool {
    c.is_alphanumeric()
        && !matches!(
            u32::from(c),
            0x3040..=0x30FF | 0x31F0..=0x31FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x2_0000..=0x3_134F
        )
}

/// The byte range of the non-empty character span `start..end` of `text`; `None` when the span is empty, inverted or
/// runs past the text's end.
pub fn char_span_byte_range(text: &str, start: u64, end: u64) -> Option<Range<usize>> {
    let (start, end) = (usize::try_from(start).ok()?, usize::try_from(end).ok()?);
    if start >= end {
        return None;
    }
    let mut bounds = text.char_indices().map(|(at, _)| at).chain(std::iter::once(text.len()));
    let byte_start = bounds.nth(start)?;
    let byte_end = bounds.nth(end - start - 1)?;
    Some(byte_start..byte_end)
}

/// The words of `text` under the character span `start..end`, or `None` when the span cannot be read there.
pub fn char_slice(text: &str, start: u64, end: u64) -> Option<String> {
    char_span_byte_range(text, start, end).map(|bytes| text[bytes].to_owned())
}

/// Every non-overlapping exact occurrence of `needle` in `haystack`, as character spans in order, at most `max` of
/// them; none for an empty needle. One pass over the haystack.
pub fn char_occurrences(haystack: &str, needle: &str, max: usize) -> Vec<CharSpan> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let width = needle.chars().count() as u64;
    let (mut from, mut chars_before) = (0_usize, 0_u64);
    while out.len() < max {
        let Some(found) = haystack[from..].find(needle) else {
            break;
        };
        let byte = from + found;
        chars_before += haystack[from..byte].chars().count() as u64;
        out.push(CharSpan { start: chars_before, end: chars_before + width });
        chars_before += width;
        from = byte + needle.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::text::remap_text_span;
    use super::*;

    fn carried(before: &str, after: &str, start: u64, end: u64) -> Option<(u64, u64)> {
        remap_text_span(before, after, CharSpan { start, end }).unwrap().map(|span| (span.start, span.end))
    }

    // The old cases of `crates/oneiron/tests/anchor_docx_scenarios.rs`, sections 1 to 4: the rule of
    // `span_after_edits` is the same for a Word paragraph and a plain text (OF-368).

    #[test]
    fn one_char_and_cjk_selections_drift_when_their_text_is_replaced() {
        assert_eq!(char_slice("Hello there", 6, 7).as_deref(), Some("t"));
        assert_eq!(carried("Hello world", "Hello there", 6, 7), None);
        assert_eq!(carried("東京は晴れ", "大阪は晴れ", 0, 2), None);
    }

    #[test]
    fn one_char_and_cjk_selections_follow_an_insert_before_them() {
        assert_eq!(carried("Hello world", "Oh, Hello world", 6, 7), Some((10, 11)));
        assert_eq!(carried("東京は晴れ", "今日、東京は晴れ", 0, 2), Some((3, 5)));
        assert_eq!(char_slice("今日、東京は晴れ", 3, 5).as_deref(), Some("東京"));
    }

    #[test]
    fn repeated_text_anchor_never_jumps_to_the_surviving_copy() {
        assert_eq!(char_slice("the cat and the dog", 12, 15).as_deref(), Some("the"));
        assert_eq!(char_slice("the cat and a dog", 0, 3).as_deref(), Some("the"));
        assert_eq!(carried("the cat and the dog", "the cat and a dog", 12, 15), None);
    }

    #[test]
    fn repeated_text_anchors_keep_their_own_occurrence() {
        assert_eq!(carried("the cat and the dog", "So the cat and the dog", 0, 3), Some((3, 6)));
        assert_eq!(carried("the cat and the dog", "So the cat and the dog", 12, 15), Some((15, 18)));
    }

    #[test]
    fn selection_drifts_when_the_same_layout_holds_other_text() {
        assert_eq!(char_slice("Plain bold tail", 4, 12).as_deref(), Some("n bold t"));
        assert_eq!(char_slice("Fresh copy here", 4, 12).as_deref(), Some("h copy h"));
        assert_eq!(carried("Plain bold tail", "Fresh copy here", 4, 12), None);
    }

    #[test]
    fn selection_survives_an_unchanged_text() {
        assert_eq!(carried("Plain bold tail", "Plain bold tail", 4, 12), Some((4, 12)));
    }

    #[test]
    fn deleted_and_rewritten_sentences_stay_visibly_unanchored() {
        assert_eq!(char_slice("Keep this. Rewrite this one.", 11, 28).as_deref(), Some("Rewrite this one."));
        assert_eq!(char_slice("Keep that. Delete this one.", 11, 27).as_deref(), Some("Delete this one."));
        assert_eq!(carried("Keep this. Rewrite this one.", "Keep this. Something else now.", 11, 28), None);
        assert_eq!(carried("Keep that. Delete this one.", "Keep that.", 11, 27), None);
    }

    /// OF-368 = A, "on small changes you should keep the spot": a typo fix, one word swapped, a partial delete, an
    /// insert inside the selection, and two words replaced by one (one replaced, one deleted) all keep the anchor.
    #[test]
    fn small_edits_inside_a_selection_keep_its_spot() {
        let cases = [
            ("We recieve the goods.", "We receive the goods.", (3, 10), (3, 10)),
            ("the red fox ran home", "the blue fox ran home", (0, 15), (0, 16)),
            ("the quick brown fox jumps", "the fox jumps", (0, 19), (0, 7)),
            ("the fox ran", "the quick brown fox ran", (0, 7), (0, 19)),
            ("Keep red blue.", "Keep gold.", (0, 14), (0, 10)),
        ];
        let words = ["recieve", "the red fox ran", "the quick brown fox", "the fox", "Keep red blue."];
        let new_words = ["receive", "the blue fox ran", "the fox", "the quick brown fox", "Keep gold."];
        for (((before, after, (start, end), now), was), will) in cases.into_iter().zip(words).zip(new_words) {
            assert_eq!(char_slice(before, start, end).as_deref(), Some(was));
            assert_eq!(char_slice(after, now.0, now.1).as_deref(), Some(will));
            assert_eq!(carried(before, after, start, end), Some(now), "{before} -> {after}");
        }
    }

    #[test]
    fn a_letter_matched_inside_another_word_never_keeps_a_span() {
        assert_eq!(carried("alpha beta", "alpha gamma", 6, 10), None);
    }

    #[test]
    fn a_span_without_words_survives_while_one_of_its_characters_stands() {
        assert_eq!(carried("a -- b", "a -- c", 2, 4), Some((2, 4)));
        assert_eq!(carried("a -- b", "a ++ b", 2, 4), None);
    }

    #[test]
    fn a_word_over_the_compared_letters_ceiling_replaced_is_replaced() {
        let long = "x".repeat(WORD_LETTERS_COMPARED_CEILING + 1);
        let typo = format!("{}y", &long[1..]);
        let mut budget = DIFF_UNITS_CEILING;
        let (old, new): (Vec<char>, Vec<char>) = (long.chars().collect(), typo.chars().collect());
        assert_eq!(keeps_most_letters(&old, &new, &mut budget), Ok(false));
        assert_eq!(keeps_most_letters(&['c', 'a', 't'], &['c', 'a', 'r', 't'], &mut budget), Ok(true));
    }

    #[test]
    fn the_byte_range_and_slice_of_a_span_count_characters() {
        assert_eq!(char_span_byte_range("aé東b", 1, 3), Some(1..6));
        assert_eq!(char_span_byte_range("aé東b", 3, 4), Some(6..7));
        assert_eq!(char_span_byte_range("abc", 0, 3), Some(0..3));
        assert_eq!(char_span_byte_range("abc", 2, 2), None);
        assert_eq!(char_span_byte_range("abc", 2, 1), None);
        assert_eq!(char_span_byte_range("abc", 1, 4), None);
        assert_eq!(char_slice("aé東b", 1, 3).as_deref(), Some("é東"));
    }

    #[test]
    fn occurrences_are_exact_non_overlapping_and_counted_in_characters() {
        let at = |start, end| CharSpan { start, end };
        assert_eq!(char_occurrences("東京 and 東京", "東京", 16), vec![at(0, 2), at(7, 9)]);
        assert_eq!(char_occurrences("aaaa", "aa", 16), vec![at(0, 2), at(2, 4)]);
        assert_eq!(char_occurrences("ab ab ab", "ab", 2), vec![at(0, 2), at(3, 5)]);
        assert_eq!(char_occurrences("ab ab", "ab", 0), vec![]);
        assert_eq!(char_occurrences("éé", "", 16), vec![]);
        assert_eq!(char_occurrences("abc", "x", 16), vec![]);
    }
}
