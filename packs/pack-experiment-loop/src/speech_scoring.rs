// PORTED FROM crates/oneiron/src/ingest/meeting_audio/metrics.rs @ fc850abbb26
//! Word error rate and labelled-cohort speaker attribution (E3) scoring: exact integer counts, no model, weight or
//! credential. A score over fixture tokens proves the scorer, never that a seat won a bake-off.
//!
//! Both scorers take any input size and run a step at a time, so a caller can stop and continue at the next call.
//! The one change from the old file: it read the clock (`Instant::now()`) to stop at a deadline; here the caller
//! hands in a step budget (reference rows, or hypothesis clusters, per call). The only refusal is memory the
//! working state cannot get. Labels are kept in ordered maps (the old `HashMap` drew a random hasher state).

use std::collections::{BTreeMap, BTreeSet};

/// Why a scorer is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScorerRefusal {
    /// Memory for the working state could not be had.
    MemoryUnavailable,
    /// A blank word id or label in a cohort's manifest.
    CohortManifestInvalid,
}

/// Exact word-error counts over caller-supplied tokens. Tokenisation is the caller's: this never lowercases, strips
/// punctuation or splits CJK text. Compare per-language arms with [`aggregate_wer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WerCounts {
    pub substitutions: u64,
    pub deletions: u64,
    pub insertions: u64,
    pub reference_len: u64,
}

impl WerCounts {
    /// Substitutions, deletions and insertions together.
    pub fn errors(&self) -> u64 {
        self.substitutions
            .saturating_add(self.deletions)
            .saturating_add(self.insertions)
    }
}

/// `len` copies of `value`, or a refusal when the memory cannot be had.
fn try_filled<T: Clone>(len: usize, value: T) -> Result<Vec<T>, ScorerRefusal> {
    let mut filled = Vec::new();
    filled
        .try_reserve_exact(len)
        .map_err(|_| ScorerRefusal::MemoryUnavailable)?;
    filled.resize(len, value);
    Ok(filled)
}

/// Steps one call may take: `None` runs to the end; `Some(n)` runs at least one and at most `n`.
fn steps_left(budget: Option<usize>, taken: usize) -> bool {
    budget.is_none_or(|limit| taken < limit.max(1))
}

/// One Levenshtein alignment, a reference row at a time: memory of two rows of the hypothesis's length, time of one
/// row per reference token. Every [`WerAlignment::advance`] takes the same two slices.
#[derive(Debug, Clone)]
pub struct WerAlignment {
    row: usize,
    empty: WerCounts,
    previous: Vec<WerCounts>,
    current: Vec<WerCounts>,
}

impl WerAlignment {
    /// An alignment of a `reference_len`-token reference against a `hypothesis_len`-token hypothesis, not started.
    pub fn new(reference_len: usize, hypothesis_len: usize) -> Result<Self, ScorerRefusal> {
        let width = hypothesis_len
            .checked_add(1)
            .ok_or(ScorerRefusal::MemoryUnavailable)?;
        let empty = WerCounts {
            substitutions: 0,
            deletions: 0,
            insertions: 0,
            reference_len: reference_len as u64,
        };
        let mut previous = try_filled(width, empty)?;
        for (n, counts) in previous.iter_mut().enumerate() {
            counts.insertions = n as u64;
        }
        Ok(Self {
            row: 0,
            empty,
            previous,
            current: try_filled(width, empty)?,
        })
    }

    /// Runs reference rows until the alignment is complete or `row_budget` rows ran. The counts once complete;
    /// `None` while rows remain, to continue on the next call.
    pub fn advance(
        &mut self,
        reference: &[&str],
        hypothesis: &[&str],
        row_budget: Option<usize>,
    ) -> Option<WerCounts> {
        let empty = self.empty;
        let mut taken = 0;
        while let Some(reference_token) = reference.get(self.row) {
            if !steps_left(row_budget, taken) {
                return None;
            }
            self.current[0] = WerCounts {
                deletions: self.row as u64 + 1,
                ..empty
            };
            for (j, hypothesis_token) in hypothesis.iter().enumerate() {
                let mut diagonal = self.previous[j];
                diagonal.substitutions += u64::from(reference_token != hypothesis_token);
                let mut deletion = self.previous[j + 1];
                deletion.deletions += 1;
                let mut insertion = self.current[j];
                insertion.insertions += 1;
                self.current[j + 1] = [diagonal, deletion, insertion]
                    .into_iter()
                    .min_by_key(WerCounts::errors)
                    .unwrap_or(empty);
            }
            std::mem::swap(&mut self.previous, &mut self.current);
            self.row += 1;
            taken += 1;
        }
        self.previous.get(hypothesis.len()).copied()
    }
}

/// Levenshtein edit counts between a reference and a hypothesis, run whole. An empty reference counts every
/// hypothesis token as an insertion; two empty slices score zero errors.
pub fn wer_counts(reference: &[&str], hypothesis: &[&str]) -> Result<WerCounts, ScorerRefusal> {
    let mut alignment = WerAlignment::new(reference.len(), hypothesis.len())?;
    Ok(alignment
        .advance(reference, hypothesis, None)
        .unwrap_or(alignment.empty))
}

/// Per-arm counts summed into one cohort total, so a short arm cannot dilute a long one.
pub fn aggregate_wer(arms: &[WerCounts]) -> WerCounts {
    arms.iter().fold(
        WerCounts {
            substitutions: 0,
            deletions: 0,
            insertions: 0,
            reference_len: 0,
        },
        |total, arm| WerCounts {
            substitutions: total.substitutions.saturating_add(arm.substitutions),
            deletions: total.deletions.saturating_add(arm.deletions),
            insertions: total.insertions.saturating_add(arm.insertions),
            reference_len: total.reference_len.saturating_add(arm.reference_len),
        },
    )
}

/// Word-level global speaker attribution, invariant to cluster names. Not time-based DER; it never enrols a speaker
/// or names a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct E3Score {
    pub correct: u64,
    pub wrong_speaker: u64,
    pub missing_words: u64,
    pub extra_words: u64,
}

/// An unreachable reduced cost: above any sum of real word counts.
const UNREACHED: i128 = i128::MAX / 4;

/// One meeting's maximum-weight one-to-one global cluster mapping, by the Hungarian method over the square of the
/// larger label set, one hypothesis cluster per step: `n` steps of O(n²) work and memory for n×n word counts. A new
/// mapping is NOT chosen per chunk.
#[derive(Debug, Clone)]
pub struct E3Assignment {
    n: usize,
    /// Words with hypothesis cluster `i` and reference cluster `j`, at `i * n + j`.
    weights: Vec<u64>,
    row_potential: Vec<i128>,
    column_potential: Vec<i128>,
    way: Vec<usize>,
    /// The row (1-based, 0 for none) each column is assigned to.
    assigned: Vec<usize>,
    reduced: Vec<i128>,
    visited: Vec<bool>,
    row: usize,
    matched: u64,
    missing_words: u64,
    extra_words: u64,
}

impl E3Assignment {
    /// The assignment of hypothesis labels `words` against reference labels `reference`, both keyed by aligned word
    /// id, not started.
    pub fn new(
        words: &BTreeMap<String, String>,
        reference: &BTreeMap<String, String>,
    ) -> Result<Self, ScorerRefusal> {
        if words
            .iter()
            .chain(reference)
            .any(|(id, label)| id.is_empty() || label.is_empty())
        {
            return Err(ScorerRefusal::CohortManifestInvalid);
        }
        let actual: Vec<&String> = words
            .values()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let expected: Vec<&String> = reference
            .values()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let n = actual.len().max(expected.len());
        let mut weights = try_filled(
            n.checked_mul(n).ok_or(ScorerRefusal::MemoryUnavailable)?,
            0u64,
        )?;
        let mut matched = 0u64;
        for (id, label) in words {
            if let Some(truth) = reference.get(id) {
                let i = actual
                    .binary_search(&label)
                    .map_err(|_| ScorerRefusal::CohortManifestInvalid)?;
                let j = expected
                    .binary_search(&truth)
                    .map_err(|_| ScorerRefusal::CohortManifestInvalid)?;
                weights[i * n + j] += 1;
                matched += 1;
            }
        }
        let width = n + 1;
        Ok(Self {
            n,
            weights,
            row_potential: try_filled(width, 0)?,
            column_potential: try_filled(width, 0)?,
            way: try_filled(width, 0)?,
            assigned: try_filled(width, 0)?,
            reduced: try_filled(width, UNREACHED)?,
            visited: try_filled(width, false)?,
            row: 0,
            matched,
            missing_words: reference.len() as u64 - matched,
            extra_words: words.len() as u64 - matched,
        })
    }

    /// Assigns hypothesis clusters until every one is, or `cluster_budget` were. The score once complete; `None`
    /// while clusters remain, to continue on the next call.
    pub fn advance(&mut self, cluster_budget: Option<usize>) -> Option<E3Score> {
        let n = self.n;
        let mut taken = 0;
        while self.row < n {
            if !steps_left(cluster_budget, taken) {
                return None;
            }
            // Rows and columns are 1-based here; column 0 holds the row being placed.
            self.assigned[0] = self.row + 1;
            self.reduced.fill(UNREACHED);
            self.visited.fill(false);
            let mut column = 0;
            loop {
                self.visited[column] = true;
                let row = self.assigned[column];
                let mut delta = UNREACHED;
                let mut next = 0;
                for j in 1..=n {
                    if self.visited[j] {
                        continue;
                    }
                    let cost = -i128::from(self.weights[(row - 1) * n + (j - 1)])
                        - self.row_potential[row]
                        - self.column_potential[j];
                    if cost < self.reduced[j] {
                        self.reduced[j] = cost;
                        self.way[j] = column;
                    }
                    if self.reduced[j] < delta {
                        delta = self.reduced[j];
                        next = j;
                    }
                }
                for j in 0..=n {
                    if self.visited[j] {
                        let assigned = self.assigned[j];
                        self.row_potential[assigned] += delta;
                        self.column_potential[j] -= delta;
                    } else {
                        self.reduced[j] -= delta;
                    }
                }
                column = next;
                if self.assigned[column] == 0 {
                    break;
                }
            }
            while column != 0 {
                let previous = self.way[column];
                self.assigned[column] = self.assigned[previous];
                column = previous;
            }
            self.row += 1;
            taken += 1;
        }
        let correct = (1..=n)
            .filter(|&j| self.assigned[j] != 0)
            .map(|j| self.weights[(self.assigned[j] - 1) * n + (j - 1)])
            .fold(0u64, u64::saturating_add);
        Some(E3Score {
            correct,
            wrong_speaker: self.matched - correct,
            missing_words: self.missing_words,
            extra_words: self.extra_words,
        })
    }
}

/// The maximum-weight global cluster mapping over aligned word ids, run whole.
pub fn e3_score(
    words: &BTreeMap<String, String>,
    reference: &BTreeMap<String, String>,
) -> Result<E3Score, ScorerRefusal> {
    let mut assignment = E3Assignment::new(words, reference)?;
    loop {
        if let Some(score) = assignment.advance(None) {
            return Ok(score);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_errors_are_exact_counts() {
        let counts = wer_counts(&["the", "cat", "sat"], &["the", "bat", "sat", "down"]).unwrap();
        assert_eq!(
            (
                counts.substitutions,
                counts.deletions,
                counts.insertions,
                counts.reference_len
            ),
            (1, 0, 1, 3)
        );
        assert_eq!(wer_counts(&[], &["a", "b"]).unwrap().insertions, 2);
        assert_eq!(wer_counts(&[], &[]).unwrap().errors(), 0);
        let total = aggregate_wer(&[counts, wer_counts(&["a"], &[]).unwrap()]);
        assert_eq!((total.errors(), total.reference_len), (3, 4));
    }

    #[test]
    fn a_step_budget_stops_and_the_next_call_goes_on_to_the_same_counts() {
        let reference = ["one", "two", "three", "four", "five"];
        let hypothesis = ["one", "too", "three", "five"];
        let mut alignment = WerAlignment::new(reference.len(), hypothesis.len()).unwrap();
        let mut calls = 0;
        let counts = loop {
            calls += 1;
            if let Some(counts) = alignment.advance(&reference, &hypothesis, Some(2)) {
                break counts;
            }
        };
        assert_eq!(calls, 3, "five rows at two a call");
        assert_eq!(counts, wer_counts(&reference, &hypothesis).unwrap());
    }

    fn labels(rows: &[(&str, &str)]) -> BTreeMap<String, String> {
        rows.iter()
            .map(|(id, label)| ((*id).to_owned(), (*label).to_owned()))
            .collect()
    }

    #[test]
    fn speaker_attribution_ignores_cluster_names_and_counts_the_rest() {
        let reference = labels(&[
            ("w1", "alice"),
            ("w2", "alice"),
            ("w3", "bob"),
            ("w4", "bob"),
            ("w5", "bob"),
        ]);
        let words = labels(&[
            ("w1", "s9"),
            ("w2", "s9"),
            ("w3", "s2"),
            ("w4", "s9"),
            ("w6", "s2"),
        ]);
        let score = e3_score(&words, &reference).unwrap();
        assert_eq!(
            score,
            E3Score {
                correct: 3,
                wrong_speaker: 1,
                missing_words: 1,
                extra_words: 1
            }
        );
        let mut stepped = E3Assignment::new(&words, &reference).unwrap();
        assert_eq!(stepped.advance(Some(1)), None);
        assert_eq!(stepped.advance(Some(1)), Some(score));
    }

    #[test]
    fn a_blank_label_is_refused() {
        assert_eq!(
            e3_score(&labels(&[("w1", "")]), &labels(&[("w1", "alice")])).unwrap_err(),
            ScorerRefusal::CohortManifestInvalid
        );
    }
}
