//! Held-out word error rate, vocabulary recall and the candidate promotion rule.

use crate::rows::Numbers;
use std::collections::BTreeSet;

/// The ten-thousandths a whole is.
pub const WHOLE: u64 = 10_000;

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_lowercase).collect()
}

/// The word-level edit distance of `hypothesis` from `reference` (substitutions, insertions, deletions), one row
/// of the table at a time, storing the shorter row.
pub fn word_edits(reference: &str, hypothesis: &str) -> u64 {
    distance(&words(reference), &words(hypothesis))
}

fn distance(r: &[String], h: &[String]) -> u64 {
    let (r, h) = if r.len() < h.len() { (h, r) } else { (r, h) };
    let mut row: Vec<u64> = (0..=h.len() as u64).collect();
    for (i, rw) in r.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i as u64 + 1;
        for (j, hw) in h.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + u64::from(rw != hw)).min(above + 1).min(row[j] + 1);
            diagonal = above;
        }
    }
    row[h.len()]
}

/// One held-out clip: its reference label and what the model in question wrote.
pub struct Pair<'a> {
    pub reference: &'a str,
    pub hypothesis: &'a str,
}

/// The numbers of one model over `pairs`: the word error rate (edits over reference words) and the recall of the
/// `vocabulary` (of the hotwords that stand in a reference, the share the hypothesis also holds), both in
/// ten-thousandths. No reference words: a rate of 0; no hotword in any reference: a recall of the whole.
pub fn numbers(pairs: &[Pair<'_>], vocabulary: &[String]) -> Numbers {
    let (mut edits, mut reference_words, mut wanted, mut found) = (0u64, 0u64, 0u64, 0u64);
    let vocabulary: Vec<String> = vocabulary.iter().map(|w| w.to_lowercase()).collect();
    for pair in pairs {
        let (r, h) = (words(pair.reference), words(pair.hypothesis));
        edits += distance(&r, &h);
        reference_words += r.len() as u64;
        if !vocabulary.is_empty() {
            let reference: BTreeSet<_> = r.into_iter().collect();
            let heard: BTreeSet<_> = h.into_iter().collect();
            for hotword in vocabulary.iter().filter(|w| reference.contains(*w)) {
                wanted += 1;
                found += u64::from(heard.contains(hotword));
            }
        }
    }
    let share = |part: u64, whole: u64, empty: u64| {
        if whole == 0 { empty } else { (part * WHOLE / whole).min(u64::from(u32::MAX)) }
    };
    Numbers {
        word_error: share(edits, reference_words, 0) as u32,
        vocabulary_recall: share(found, wanted, WHOLE) as u32,
        clips: pairs.len() as u32,
    }
}

/// Why a candidate is not promoted: the number that is worse, or that neither is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotBetter {
    WordErrorWorse,
    RecallWorse,
    NeitherBetter,
    /// The two were not measured on the same held-out clips.
    OtherClips,
    /// The candidate has no held-out numbers: no held-out clip of the person carried their own label.
    NoNumbers,
}

impl NotBetter {
    /// The one line the answer says (no clip, no label, no word of the vocabulary).
    pub fn says(self) -> &'static str {
        match self {
            NotBetter::WordErrorWorse => "its word error rate on the held-out clips is worse than the adapter in force",
            NotBetter::RecallWorse => "its vocabulary recall on the held-out clips is worse than the adapter in force",
            NotBetter::NeitherBetter => "neither its word error rate nor its vocabulary recall is better than the adapter in force",
            NotBetter::OtherClips => "it was measured on other held-out clips than the adapter in force",
            NotBetter::NoNumbers => "it has no held-out numbers: no held-out clip carries the person's own label",
        }
    }
}

/// The rule of promotion: on the same held-out clips, the candidate's word error rate and vocabulary recall are both
/// not worse than those of the model in force (an adapter, or the stock base) and one is better.
pub fn verdict(candidate: &Numbers, in_force: &Numbers) -> Result<(), NotBetter> {
    if candidate.clips == 0 {
        return Err(NotBetter::NoNumbers);
    }
    if candidate.clips != in_force.clips {
        return Err(NotBetter::OtherClips);
    }
    if candidate.word_error > in_force.word_error {
        return Err(NotBetter::WordErrorWorse);
    }
    if candidate.vocabulary_recall < in_force.vocabulary_recall {
        return Err(NotBetter::RecallWorse);
    }
    if candidate.word_error == in_force.word_error && candidate.vocabulary_recall == in_force.vocabulary_recall {
        return Err(NotBetter::NeitherBetter);
    }
    Ok(())
}
