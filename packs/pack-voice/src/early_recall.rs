// PORTED FROM crates/oneiron/src/voice_cascade/retrieval.rs @ fc850abbb26
//! Recall on unfinished speech: which partial fires `recall.ask` again, and
//! what the end of the utterance reuses. With it the rules of
//! `crates/oneiron/src/speculative.rs` (lines 1 to 30, 125 to 160, 220 to
//! 275, 320 to 410, 515 to 529), whose runner the spine replaces with
//! `recall.ask` under `voice.recall.deadline`.
//!
//! Recall fires again only when the named things or the weighty words of
//! the partial change (its signature), at most `voice.early_recall.fires`
//! times an utterance; never per word. The end of the speech promotes the
//! last landed early result as it is when its signature is unchanged, else
//! asks once at full rows and fills the shortfall from the early result. A
//! prepared result is handed over once (the state is consumed). The state
//! is a plain value the spine carries between parts.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The most names and words one partial's signature is made of. A ceiling
/// set high: past it the partial is refused (`EarlyRecallRefusal::TooManyTerms`).
pub const MAX_SIGNATURE_TERMS: usize = 4_096;

/// Why early recall refused a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EarlyRecallRefusal {
    /// A row count of `voice.early_recall.rows` is 0 (the old "limits must
    /// be greater than zero").
    ZeroRows,
    /// A partial's revision did not rise above the last one taken.
    RevisionMustAdvance,
    /// More than [`MAX_SIGNATURE_TERMS`] names and words in one partial.
    TooManyTerms,
}

/// The limits, read from `voice.early_recall.fires` and
/// `voice.early_recall.rows` (8 for each early try, 32 at the end).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EarlyRecallLimits {
    pub max_fires: u32,
    pub early_rows: u32,
    pub final_rows: u32,
}

/// The named things and weighty words of a partial, each trimmed, empties
/// dropped, sorted and without repeats (retrieval.rs `enrich`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartialTerms {
    pub entity_labels: Vec<String>,
    pub salient_terms: Vec<String>,
}

impl PartialTerms {
    /// The terms as the extraction gave them, cleaned as above.
    ///
    /// # Errors
    /// [`EarlyRecallRefusal::TooManyTerms`] past [`MAX_SIGNATURE_TERMS`].
    pub fn cleaned(entity_labels: Vec<String>, salient_terms: Vec<String>) -> Result<Self, EarlyRecallRefusal> {
        if entity_labels.len().saturating_add(salient_terms.len()) > MAX_SIGNATURE_TERMS {
            return Err(EarlyRecallRefusal::TooManyTerms);
        }
        let clean = |list: Vec<String>| {
            let mut list: Vec<String> =
                list.iter().map(|term| term.trim().to_owned()).filter(|term| !term.is_empty()).collect();
            list.sort();
            list.dedup();
            list
        };
        Ok(Self { entity_labels: clean(entity_labels), salient_terms: clean(salient_terms) })
    }

    /// The meaning signature: labels and words, lowercased, as one set.
    #[must_use]
    pub fn signature(&self) -> BTreeSet<String> {
        self.entity_labels
            .iter()
            .chain(&self.salient_terms)
            .map(|term| term.trim().to_lowercase())
            .filter(|term| !term.is_empty())
            .collect()
    }
}

/// What to do with a partial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FireStep {
    /// Ask `recall.ask` for `rows` rows; report the answer with
    /// [`EarlyRecall::fired`] and this signature.
    Fire { rows: u32, signature: BTreeSet<String> },
    /// The signature is the last fired one.
    SkipUnchanged,
    /// No name or word yet: nothing meaningful.
    SkipEmptySignature,
    /// `voice.early_recall.fires` reached.
    SkipFiresSpent,
}

/// How an early try ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FireOutcome<C> {
    /// The rows came back; `partial` when the deadline cut it short.
    Landed { rows: Vec<C>, partial: bool },
    /// Not done by the deadline: the try counts, the warm result and the
    /// signature stay those of the last try that landed.
    MissedDeadline,
}

/// What to do at the end of the utterance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinalStep {
    /// The signature is the last landed try's: promote it, no more recall.
    Promote,
    /// Ask `recall.ask` once for `rows` rows, then [`EarlyRecall::merge_final`].
    Ask { rows: u32 },
}

/// The rows a reply is made with, and how they were found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecallResult<C> {
    pub rows: Vec<C>,
    /// The last early try's rows, handed on with no new recall.
    pub promoted: bool,
    /// Early rows appended after the final rows, up to the final count.
    pub warm_appended: usize,
    /// A deadline cut it short.
    pub partial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Warm<C> {
    rows: Vec<C>,
    partial: bool,
}

/// Early recall for one utterance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EarlyRecall<C> {
    last_signature: BTreeSet<String>,
    fires_used: u32,
    warm: Option<Warm<C>>,
    last_revision: Option<u64>,
}

impl<C> Default for EarlyRecall<C> {
    fn default() -> Self {
        Self { last_signature: BTreeSet::new(), fires_used: 0, warm: None, last_revision: None }
    }
}

impl<C> EarlyRecall<C> {
    /// Tries spent on this utterance.
    #[must_use]
    pub fn fires_used(&self) -> u32 {
        self.fires_used
    }

    /// The last landed try's rows.
    #[must_use]
    pub fn warm_rows(&self) -> &[C] {
        self.warm.as_ref().map_or(&[], |warm| warm.rows.as_slice())
    }

    /// A partial or a final's revision must rise above the last one taken.
    ///
    /// # Errors
    /// [`EarlyRecallRefusal::RevisionMustAdvance`].
    pub fn check_revision(&self, revision: u64) -> Result<(), EarlyRecallRefusal> {
        if self.last_revision.is_some_and(|last| revision <= last) {
            return Err(EarlyRecallRefusal::RevisionMustAdvance);
        }
        Ok(())
    }

    /// Whether `terms` of the partial at `revision` fire a try. A skip
    /// takes the revision here; a try takes it when it ends
    /// ([`Self::fired`]), so a try that failed leaves it retryable within
    /// the count, and so does a refusal.
    ///
    /// # Errors
    /// [`EarlyRecallRefusal::RevisionMustAdvance`]; [`EarlyRecallRefusal::ZeroRows`]
    /// when a try would fire with 0 rows.
    pub fn plan_fire(
        &mut self,
        revision: u64,
        terms: &PartialTerms,
        limits: EarlyRecallLimits,
    ) -> Result<FireStep, EarlyRecallRefusal> {
        self.check_revision(revision)?;
        let skip = if self.fires_used >= limits.max_fires {
            Some(FireStep::SkipFiresSpent)
        } else if terms.signature().is_empty() {
            Some(FireStep::SkipEmptySignature)
        } else if terms.signature() == self.last_signature {
            Some(FireStep::SkipUnchanged)
        } else {
            None
        };
        if let Some(skip) = skip {
            self.last_revision = Some(revision);
            return Ok(skip);
        }
        let signature = terms.signature();
        if limits.early_rows == 0 {
            return Err(EarlyRecallRefusal::ZeroRows);
        }
        Ok(FireStep::Fire { rows: limits.early_rows, signature })
    }

    /// The try for `signature` of the partial at `revision` ended. It
    /// counts either way; only a landed one moves the warm rows and the
    /// signature. A try that failed is not reported: nothing moves.
    pub fn fired(&mut self, revision: u64, signature: BTreeSet<String>, outcome: FireOutcome<C>) {
        self.last_revision = Some(revision);
        self.fires_used = self.fires_used.saturating_add(1);
        if let FireOutcome::Landed { rows, partial } = outcome {
            self.warm = Some(Warm { rows, partial });
            self.last_signature = signature;
        }
    }

    /// What the end of the utterance at `revision` does with `terms`.
    ///
    /// # Errors
    /// [`EarlyRecallRefusal::RevisionMustAdvance`]; [`EarlyRecallRefusal::ZeroRows`]
    /// when it would ask with 0 rows.
    pub fn plan_final(
        &self,
        revision: u64,
        terms: &PartialTerms,
        limits: EarlyRecallLimits,
    ) -> Result<FinalStep, EarlyRecallRefusal> {
        self.check_revision(revision)?;
        if terms.signature() == self.last_signature && self.warm.is_some() {
            return Ok(FinalStep::Promote);
        }
        if limits.final_rows == 0 {
            return Err(EarlyRecallRefusal::ZeroRows);
        }
        Ok(FinalStep::Ask { rows: limits.final_rows })
    }

    /// The last landed try, promoted as it is: handed over once. `None`
    /// when no try landed.
    #[must_use]
    pub fn promote(self) -> Option<RecallResult<C>> {
        self.warm.map(|warm| RecallResult { rows: warm.rows, promoted: true, warm_appended: 0, partial: warm.partial })
    }

    /// The final ask's rows (`None` when it missed the deadline: only the
    /// warm rows come back), then the warm rows absent from them, in warm
    /// order, up to `final_rows`; a warm row repeated is appended once.
    #[must_use]
    pub fn merge_final<K: Ord>(
        self,
        fresh: Option<(Vec<C>, bool)>,
        final_rows: u32,
        key: impl Fn(&C) -> K,
    ) -> RecallResult<C> {
        let (mut rows, partial) = fresh.unwrap_or((Vec::new(), true));
        let limit = usize::try_from(final_rows).unwrap_or(usize::MAX);
        let mut seen: BTreeSet<K> = rows.iter().map(&key).collect();
        let mut warm_appended = 0;
        for candidate in self.warm.into_iter().flat_map(|warm| warm.rows) {
            if rows.len() >= limit {
                break;
            }
            if !seen.insert(key(&candidate)) {
                continue;
            }
            rows.push(candidate);
            warm_appended += 1;
        }
        RecallResult { rows, promoted: false, warm_appended, partial }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: EarlyRecallLimits = EarlyRecallLimits { max_fires: 2, early_rows: 8, final_rows: 3 };

    fn terms(labels: &[&str], words: &[&str]) -> PartialTerms {
        let owned = |list: &[&str]| list.iter().map(|term| (*term).to_owned()).collect();
        PartialTerms::cleaned(owned(labels), owned(words)).expect("within the ceiling")
    }

    #[test]
    fn recall_fires_again_only_when_the_meaning_changes_and_at_most_the_set_count() {
        let mut recall: EarlyRecall<u32> = EarlyRecall::default();
        assert_eq!(recall.plan_fire(1, &terms(&[], &[" "]), LIMITS), Ok(FireStep::SkipEmptySignature));
        let FireStep::Fire { rows, signature } = recall.plan_fire(2, &terms(&["Tokyo"], &[]), LIMITS).expect("plans") else {
            panic!("a new meaning fires");
        };
        assert_eq!(rows, 8);
        recall.fired(2, signature, FireOutcome::Landed { rows: vec![1, 2], partial: false });
        assert_eq!(recall.plan_fire(3, &terms(&[" tokyo "], &[]), LIMITS), Ok(FireStep::SkipUnchanged));
        let Ok(FireStep::Fire { signature, .. }) = recall.plan_fire(4, &terms(&["Tokyo"], &["launch"]), LIMITS) else {
            panic!("a changed meaning fires");
        };
        recall.fired(4, signature, FireOutcome::MissedDeadline);
        assert_eq!(recall.warm_rows(), &[1, 2], "a missed try keeps the last landed rows");
        assert_eq!(recall.plan_fire(5, &terms(&["Osaka"], &[]), LIMITS), Ok(FireStep::SkipFiresSpent));
    }

    #[test]
    fn the_revision_must_rise_and_zero_rows_is_refused() {
        let mut recall: EarlyRecall<u32> = EarlyRecall::default();
        assert!(recall.plan_fire(5, &terms(&[], &[]), LIMITS).is_ok());
        assert_eq!(recall.plan_fire(5, &terms(&[], &[]), LIMITS), Err(EarlyRecallRefusal::RevisionMustAdvance));
        assert_eq!(recall.check_revision(4), Err(EarlyRecallRefusal::RevisionMustAdvance));
        let zero = EarlyRecallLimits { early_rows: 0, final_rows: 0, ..LIMITS };
        assert_eq!(recall.plan_fire(6, &terms(&["a"], &[]), zero), Err(EarlyRecallRefusal::ZeroRows));
        assert_eq!(recall.plan_final(6, &terms(&["a"], &[]), zero), Err(EarlyRecallRefusal::ZeroRows));
        let many = vec!["x".to_owned(); MAX_SIGNATURE_TERMS + 1];
        assert_eq!(PartialTerms::cleaned(many, Vec::new()), Err(EarlyRecallRefusal::TooManyTerms));
    }

    #[test]
    fn the_end_promotes_an_unchanged_meaning_and_otherwise_fills_the_shortfall_once() {
        let mut recall: EarlyRecall<u32> = EarlyRecall::default();
        let Ok(FireStep::Fire { signature, .. }) = recall.plan_fire(1, &terms(&["Tokyo"], &[]), LIMITS) else {
            panic!("fires");
        };
        recall.fired(1, signature, FireOutcome::Landed { rows: vec![7, 8, 8, 9], partial: true });
        assert_eq!(recall.plan_final(2, &terms(&["TOKYO"], &[]), LIMITS), Ok(FinalStep::Promote));
        let promoted = recall.clone().promote().expect("landed");
        assert!(promoted.promoted && promoted.partial);
        assert_eq!(recall.plan_final(2, &terms(&["Kyoto"], &[]), LIMITS), Ok(FinalStep::Ask { rows: 3 }));
        let merged = recall.clone().merge_final(Some((vec![8], false)), 3, |row| *row);
        assert_eq!((merged.rows, merged.warm_appended, merged.promoted), (vec![8, 7, 9], 2, false));
        let missed = recall.merge_final(None, 3, |row| *row);
        assert_eq!((missed.rows, missed.partial), (vec![7, 8, 9], true));
    }
}
