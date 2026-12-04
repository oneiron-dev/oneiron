// PORTED FROM crates/oneiron/src/edit_distance/miner/mining.rs @ fc850abbb26
// TONE_LEXICON, MAX_SUBSTITUTION_TOKENS: PORTED FROM crates/oneiron/src/edit_distance/miner/config.rs @ fc850abbb26
// MinableRegions, reconstructed_hunk_lines: PORTED FROM crates/oneiron/src/edit_distance/miner/hunks.rs @ fc850abbb26
//! The substitutions a correction made, as the miner of patterns clusters them: the changed run between the common
//! prefix and suffix, widened to whole tokens and normalized, so that one person's repeated correction recurs across
//! pieces of work that share nothing else. And which of a judged amendment's substitutions the miner may take.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The longest side of a substitution the miner clusters, in tokens. Past it the edit is a rewrite, not a recurring
/// correction: a nine-token replacement is almost never made twice verbatim.
pub const MAX_SUBSTITUTION_TOKENS: usize = 8;

/// The largest text the extractor reads, in bytes. A ceiling that keeps the process alive, not a policy.
pub const MAX_MINED_TEXT_BYTES: usize = 16 * 1024 * 1024;

/// The tone and stop words a phrasing preference is made of (greetings, sign-offs, politeness, hedges, and the
/// function words that ride with them), SORTED: membership is a binary search. Closed and small on purpose: a word
/// not here is content, and content goes to a proposal a person reads, never to a preference that quietly reshapes
/// every later draft.
pub const TONE_LEXICON: [&str; 74] = [
    "a", "actually", "all", "an", "and", "any", "as", "at", "be", "best", "but", "by", "cheers", "dear", "do", "for",
    "from", "greetings", "hello", "hey", "hi", "i", "if", "in", "is", "it", "just", "kind", "kindly", "madam",
    "many", "maybe", "me", "my", "of", "on", "only", "or", "our", "perhaps", "please", "possibly", "quite", "rather",
    "really", "regards", "respectfully", "sincerely", "sir", "so", "some", "somewhat", "thank", "thanks", "that",
    "the", "their", "them", "then", "this", "to", "truly", "us", "very", "warm", "warmly", "was", "we", "were",
    "with", "yes", "you", "your", "yours",
];

/// Why a text is not mined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinerRefusal {
    /// A text past [`MAX_MINED_TEXT_BYTES`].
    TextTooLarge,
}

impl MinerRefusal {
    /// The refusal's word.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::TextTooLarge => "attribution.mined_text_too_large",
        }
    }
}

/// One normalized substitution: what the person replaced, and with what.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Substitution {
    pub from: String,
    pub to: String,
}

/// Which lane a substitution goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubstitutionClass {
    /// Every token on both sides is in the tone lexicon: a phrasing swap, a style for `persona`.
    Lexical,
    /// A token on one side is content: a correction of substance, a candidate edit for `skills`.
    Content,
}

impl SubstitutionClass {
    /// The class's word.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Lexical => "lexical",
            Self::Content => "content",
        }
    }

    /// The fixed reason a proposal quotes, so two readers quote the same sentence.
    #[must_use]
    pub const fn rationale(self) -> &'static str {
        match self {
            Self::Lexical => "every token on both sides is in the tone lexicon",
            Self::Content => "at least one token on one side is outside the tone lexicon",
        }
    }
}

/// The normalized substitution between two texts, or `None` when the change is not one: a run empty on either side
/// (an insertion or a deletion), the same run after normalizing, a side past [`MAX_SUBSTITUTION_TOKENS`], or a
/// text past [`MAX_MINED_TEXT_BYTES`]. Emptiness is judged on the RAW region, before widening: `hello` to
/// `hello there` is an insertion, not the substitution `hello` to `hello there`.
#[must_use]
pub fn substitution_pair(before: &str, after: &str) -> Option<Substitution> {
    if before.len() > MAX_MINED_TEXT_BYTES || after.len() > MAX_MINED_TEXT_BYTES {
        return None;
    }
    let before: Vec<char> = before.chars().collect();
    let after: Vec<char> = after.chars().collect();
    let (prefix, suffix) = common_affix(&before, &after);
    if prefix == before.len() - suffix || prefix == after.len() - suffix {
        return None;
    }
    let (start, before_end, after_end) = token_aligned(&before, &after, prefix, suffix);
    let from = normalize_run(&before[start..before_end]);
    let to = normalize_run(&after[start..after_end]);
    if from.is_empty() || to.is_empty() || from == to {
        return None;
    }
    if token_count(&from) > MAX_SUBSTITUTION_TOKENS || token_count(&to) > MAX_SUBSTITUTION_TOKENS {
        return None;
    }
    Some(Substitution { from, to })
}

/// The lines a line-for-line rewrite replaced. Deliberately narrow: after the common leading and trailing lines are
/// trimmed, the two middles must be the SAME length; otherwise any pairing is a guess, and a wrong cluster is worse
/// than none because it can reach the count that makes a pattern.
///
/// # Errors
///
/// [`MinerRefusal::TextTooLarge`].
pub fn line_substitutions(before: &str, after: &str) -> Result<Vec<Substitution>, MinerRefusal> {
    Ok(paired_lines(before, after)?.into_iter().map(|(pair, _)| pair).collect())
}

/// The line pairs of two ends of a piece of work, each beside its line in the full texts (`prefix + index`), the
/// one helper the judge and the miner both read through so their positions cannot drift (FIX 12715). A line past
/// `i32` carries no position and is mined only with the whole window, never a saturated collision.
///
/// # Errors
///
/// [`MinerRefusal::TextTooLarge`].
pub fn paired_lines(before: &str, after: &str) -> Result<Vec<(Substitution, Option<i32>)>, MinerRefusal> {
    if before.len() > MAX_MINED_TEXT_BYTES || after.len() > MAX_MINED_TEXT_BYTES {
        return Err(MinerRefusal::TextTooLarge);
    }
    let before: Vec<&str> = before.lines().collect();
    let after: Vec<&str> = after.lines().collect();
    let (prefix, suffix) = common_affix(&before, &after);
    let left = &before[prefix..before.len() - suffix];
    let right = &after[prefix..after.len() - suffix];
    if left.len() != right.len() {
        return Ok(Vec::new());
    }
    Ok(left
        .iter()
        .zip(right)
        .enumerate()
        .filter_map(|(index, (removed, added))| {
            let pair = substitution_pair(removed, added)?;
            Some((pair, i32::try_from(prefix + index).ok()))
        })
        .collect())
}

/// The endpoint lines at which one changed region (a hunk) made its substitutions: each paired endpoint line whose
/// pair is one of the hunk's own (its whole-text pair or its line pairs). Empty when the hunk makes none or the ends
/// pair to nothing: such a hunk stays held. Positions, never the hunk's text (FIX 12715).
///
/// # Errors
///
/// [`MinerRefusal::TextTooLarge`].
pub fn reconstructed_hunk_lines(
    endpoint_before: &str,
    endpoint_after: &str,
    hunk_before: &str,
    hunk_after: &str,
) -> Result<Vec<i32>, MinerRefusal> {
    let hunk_pairs: BTreeSet<Substitution> = substitution_pair(hunk_before, hunk_after)
        .into_iter()
        .chain(line_substitutions(hunk_before, hunk_after)?)
        .collect();
    if hunk_pairs.is_empty() {
        return Ok(Vec::new());
    }
    let lines: BTreeSet<i32> = paired_lines(endpoint_before, endpoint_after)?
        .into_iter()
        .filter_map(|(pair, line)| if hunk_pairs.contains(&pair) { line } else { None })
        .collect();
    Ok(lines.into_iter().collect())
}

/// Routes one substitution: the tone lexicon on BOTH sides is a phrasing swap, anything else is content. A token is
/// read without the punctuation that rides on prose, so `regards,` is the sign-off it plainly is.
#[must_use]
pub fn classify_substitution(from: &str, to: &str) -> SubstitutionClass {
    let lexical = from
        .split_whitespace()
        .chain(to.split_whitespace())
        .all(|token| TONE_LEXICON.binary_search(&trim_token(token)).is_ok());
    if lexical { SubstitutionClass::Lexical } else { SubstitutionClass::Content }
}

/// Which of a judged amendment's substitutions the miner may take (FIX 9808). `R` is the position a region's
/// substitution was located at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MinableRegions<R: Ord> {
    /// No share is unclear: every substitution the amendment shows.
    Whole,
    /// A share is unclear: only a position a clear region made and no unclear region did.
    Clear(BTreeSet<R>),
}

impl<R: Ord + Clone> MinableRegions<R> {
    /// What a judgment lets the miner take, from whether it holds an unclear share and each region's (clear or
    /// not, positions). `None` when it is held whole: every region unclear, or no clear region made a position of
    /// its own. Nothing of an unclear region is taken, not even a substitution a clear region also made.
    #[must_use]
    pub fn of<'a, I>(has_unclear_share: bool, regions: I) -> Option<Self>
    where
        R: 'a,
        I: IntoIterator<Item = (bool, &'a [R])>,
    {
        if !has_unclear_share {
            return Some(Self::Whole);
        }
        let mut clear = BTreeSet::new();
        let mut held = BTreeSet::new();
        for (is_clear, positions) in regions {
            let into = if is_clear { &mut clear } else { &mut held };
            into.extend(positions.iter().cloned());
        }
        clear.retain(|position| !held.contains(position));
        (!clear.is_empty()).then_some(Self::Clear(clear))
    }

    /// Whether the miner may take the substitution at `position`. One with no position (its text did not read)
    /// is taken only with the whole window.
    #[must_use]
    pub fn admits(&self, position: Option<&R>) -> bool {
        match self {
            Self::Whole => true,
            Self::Clear(positions) => position.is_some_and(|position| positions.contains(position)),
        }
    }
}

/// Widens the changed region out to the whitespace on either side, so the pair is whole tokens (`regards` to
/// `cheers` share a trailing `s`; the raw run `regard` to `cheer` is in no lexicon). Both ends move in lockstep,
/// which the affixes guarantee.
fn token_aligned(before: &[char], after: &[char], prefix: usize, suffix: usize) -> (usize, usize, usize) {
    let mut start = prefix;
    while start > 0 && !before[start - 1].is_whitespace() {
        start -= 1;
    }
    let mut before_end = before.len() - suffix;
    let mut after_end = after.len() - suffix;
    while before_end < before.len() && !before[before_end].is_whitespace() {
        before_end += 1;
        after_end += 1;
    }
    (start, before_end, after_end)
}

/// Lowercase, trim, collapse whitespace; nothing else: the signal is the recurrence of the LITERAL correction.
fn normalize_run(run: &[char]) -> String {
    run.iter().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn token_count(normalized: &str) -> usize {
    normalized.split_whitespace().count()
}

fn trim_token(token: &str) -> &str {
    token.trim_matches(|character: char| !character.is_alphanumeric())
}

/// The shared leading and trailing run of two slices. They never overlap on the shorter side, or a repeated run
/// (`a a a` to `a a a a a`) would count one element twice and give a negative middle.
fn common_affix<T: PartialEq>(before: &[T], after: &[T]) -> (usize, usize) {
    let prefix = before.iter().zip(after).take_while(|(left, right)| left == right).count();
    let budget = before.len().min(after.len()) - prefix;
    let suffix = before
        .iter()
        .rev()
        .zip(after.iter().rev())
        .take(budget)
        .take_while(|(left, right)| left == right)
        .count();
    (prefix, suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(from: &str, to: &str) -> Option<Substitution> {
        Some(Substitution { from: from.into(), to: to.into() })
    }

    #[test]
    fn the_lexicon_is_sorted_so_membership_is_a_binary_search() {
        assert!(TONE_LEXICON.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn a_pair_is_whole_tokens_normalized_and_an_insertion_is_no_pair() {
        assert_eq!(substitution_pair("Best regards, all", "Best cheers, all"), pair("regards,", "cheers,"));
        assert_eq!(substitution_pair("hello", "hello there"), None);
        assert_eq!(substitution_pair("say Hi", "say hi"), None, "the same after normalizing");
        assert_eq!(substitution_pair("a a a", "a a a a a"), None, "affixes never overlap");
        assert_eq!(substitution_pair("x 1 2 3 4 5 6 7 8 9", "x y"), None, "a rewrite");
        assert_eq!(classify_substitution("regards,", "cheers,"), SubstitutionClass::Lexical);
        assert_eq!(classify_substitution("monday", "tuesday"), SubstitutionClass::Content);
    }

    #[test]
    fn lines_pair_only_when_the_middles_have_the_same_length() {
        let pairs = line_substitutions("a\nHi team\nz", "a\nHey team\nz").unwrap();
        assert_eq!(pairs, vec![Substitution { from: "hi".into(), to: "hey".into() }]);
        assert!(line_substitutions("a\nb\nz", "a\nc\nd\nz").unwrap().is_empty());
        assert_eq!(
            paired_lines("k\nHi team\nz", "k\nHey team\nz").unwrap(),
            vec![(Substitution { from: "hi".into(), to: "hey".into() }, Some(1))]
        );
    }

    /// FIX 12715: the judge and the miner name the same endpoint line for a hunk.
    #[test]
    fn fix_12715_a_hunk_is_located_at_its_endpoint_lines() {
        let lines = reconstructed_hunk_lines("top\nHi team\nmid\nThanks\n", "top\nHey team\nmid\nCheers\n", "Hi team", "Hey team")
            .unwrap();
        assert_eq!(lines, vec![1]);
        assert!(reconstructed_hunk_lines("a", "b", "same", "same").unwrap().is_empty());
    }

    /// FIX 9808: a partly unclear amendment is mined by region; nothing an unclear region made is taken.
    #[test]
    fn fix_9808_a_partly_unclear_amendment_mines_only_its_clear_regions() {
        let clear = [1, 2];
        let held = [2, 3];
        let minable = MinableRegions::of(true, [(true, &clear[..]), (false, &held[..])]).unwrap();
        assert!(minable.admits(Some(&1)));
        assert!(!minable.admits(Some(&2)));
        assert!(!minable.admits(Some(&3)));
        assert!(!minable.admits(None));
        assert_eq!(MinableRegions::<i32>::of(true, [(false, &held[..])]), None);
        assert_eq!(MinableRegions::<i32>::of(false, []), Some(MinableRegions::Whole));
        assert!(MinableRegions::<i32>::Whole.admits(None));
    }

    #[test]
    fn a_text_past_the_ceiling_is_refused_by_name() {
        let big = "x".repeat(MAX_MINED_TEXT_BYTES + 1);
        assert_eq!(line_substitutions(&big, "y"), Err(MinerRefusal::TextTooLarge));
        assert_eq!(substitution_pair(&big, "y"), None);
    }
}
