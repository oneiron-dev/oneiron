// PORTED FROM crates/oneiron/src/dreamer_consolidation/strength.rs @ fc850abbb26
// (with crates/oneiron-dreamer/src/strength_scoring.rs and the scoring half of
// crates/oneiron-records/src/dreamer_consolidation/selection.rs, which compute the same score)
//! A claim's strength: four signals and their weighted sum. Strength ORDERS work and proves nothing; age alone
//! lowers no confidence. And the archive's fence: only the caller's own generated claim that is live, approved,
//! with nothing pending and quiet for the window may be archived; a restore starts a fresh quiet window.

use core_pack_api::rows::memory::EntityId;
use std::collections::{BTreeMap, BTreeSet};

/// Ceiling of sources handed in by one call (a caller chooses it).
pub const SOURCES_PER_CALL_AT_MOST: usize = 4_096;
/// Ceiling of the sources one claim's observations keep.
pub const SOURCES_PER_CLAIM_AT_MOST: usize = 65_536;
/// The prefix of a sitting-bound turn's variety key, which keeps it apart from a bare speaker key (FIX 395).
const SITTING_KEY_PREFIX: &str = "session:";

/// The four signals, each in `[0, 1]`.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StrengthSignals {
    pub type_prior: f64,
    pub frequency: f64,
    pub recency: f64,
    pub diversity: f64,
}

/// The weights of the Setting `consolidate.strength.w` (type 0.7; frequency, recency and variety 0.1 each).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StrengthWeights {
    pub type_prior: f64,
    pub frequency: f64,
    pub recency: f64,
    pub diversity: f64,
}

impl Default for StrengthWeights {
    fn default() -> Self {
        StrengthWeights { type_prior: 0.7, frequency: 0.1, recency: 0.1, diversity: 0.1 }
    }
}

/// How raw counts become signals: the priors by predicate and the three scales.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StrengthScales {
    pub type_priors: BTreeMap<String, f64>,
    pub default_type_prior: f64,
    pub frequency_scale: u64,
    pub diversity_scale: u64,
    pub recency_window_ms: u64,
}

/// Why a strength value or policy was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrengthRefusal {
    /// A weight is not a finite value in `[0, 1]`, or the type's weight does not outweigh the three others.
    WeightsInvalid,
    /// A prior is not in `[0, 1]`, or a scale or the recency window is 0.
    ScalesInvalid,
    /// A signal is not a finite value in `[0, 1]`.
    SignalOutsideUnit,
    /// The archive's floor is not in `[0, 1]`, or its quiet window is 0.
    ArchivePolicyInvalid,
    /// Observations kept for one predicate were handed in for another.
    PredicateChanged,
    TooManySources { at_most: usize },
}

/// True for a finite value in `[0, 1]`.
pub fn is_unit(n: f64) -> bool {
    n.is_finite() && (0.0..=1.0).contains(&n)
}

/// The old policy's rule: every weight in `[0, 1]`, and the type's weight above the sum of the other three.
pub fn check_weights(w: &StrengthWeights) -> Result<(), StrengthRefusal> {
    let all = [w.type_prior, w.frequency, w.recency, w.diversity];
    if all.iter().any(|n| !is_unit(*n)) || w.type_prior <= w.frequency + w.recency + w.diversity {
        return Err(StrengthRefusal::WeightsInvalid);
    }
    Ok(())
}

pub fn check_scales(s: &StrengthScales) -> Result<(), StrengthRefusal> {
    if s.frequency_scale == 0
        || s.diversity_scale == 0
        || s.recency_window_ms == 0
        || !is_unit(s.default_type_prior)
        || s.type_priors.values().any(|n| !is_unit(*n))
    {
        return Err(StrengthRefusal::ScalesInvalid);
    }
    Ok(())
}

/// The signals of raw evidence, operation for operation as the old rule: the predicate's prior (else the
/// default), count over its scale, one minus age over the window, variety over its scale, each capped at 1.
pub fn signals_from_evidence(
    predicate: &str,
    count: u64,
    latest_ms: u64,
    diversity: u64,
    now_ms: u64,
    scales: &StrengthScales,
) -> Result<StrengthSignals, StrengthRefusal> {
    check_scales(scales)?;
    Ok(StrengthSignals {
        type_prior: scales.type_priors.get(predicate).copied().unwrap_or(scales.default_type_prior),
        frequency: (count as f64 / scales.frequency_scale as f64).min(1.0),
        recency: 1.0 - (now_ms.saturating_sub(latest_ms) as f64 / scales.recency_window_ms as f64).min(1.0),
        diversity: (diversity as f64 / scales.diversity_scale as f64).min(1.0),
    })
}

/// Only the four named signals are read; any other name (surprise, perplexity) has no input in the score.
pub fn signals_from_named(values: &BTreeMap<String, f64>) -> StrengthSignals {
    let get = |key: &str| values.get(key).copied().unwrap_or_default();
    StrengthSignals { type_prior: get("type_prior"), frequency: get("frequency"), recency: get("recency"), diversity: get("diversity") }
}

/// The weighted sum, in the old order of terms. Refused when the weights or a signal break the rule.
pub fn strength_score(s: StrengthSignals, w: &StrengthWeights) -> Result<f64, StrengthRefusal> {
    check_weights(w)?;
    if [s.type_prior, s.frequency, s.recency, s.diversity].iter().any(|n| !is_unit(*n)) {
        return Err(StrengthRefusal::SignalOutsideUnit);
    }
    Ok(s.type_prior * w.type_prior + s.frequency * w.frequency + s.recency * w.recency + s.diversity * w.diversity)
}

/// The archive pass's policy: the Settings `consolidate.archive.below` and `consolidate.archive.quiet_ms`.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ArchivePolicy {
    /// Only a score STRICTLY below it is offered to the archive.
    pub archive_below: f64,
    /// Time without newly observed independent evidence.
    pub quiet_ms: u64,
}

pub fn check_archive_policy(p: &ArchivePolicy) -> Result<(), StrengthRefusal> {
    if !is_unit(p.archive_below) || p.quiet_ms == 0 {
        return Err(StrengthRefusal::ArchivePolicyInvalid);
    }
    Ok(())
}

/// Whether the strength page offers a claim of this score to the archive pass.
pub fn offered_to_archive(score: f64, policy: &ArchivePolicy) -> bool {
    score < policy.archive_below
}

/// The variety key of one turn of evidence (FIX 395, ruling FIX395-DIVERSITY-KEY = C): one key per (sitting,
/// speaker) when the turn joined a sitting, so a fact said in three sittings counts three times and two
/// speakers of one sitting count apart; a turn of no sitting keeps its speaker alone, trimmed, in lower case.
pub fn turn_diversity_key(speaker: &str, sitting: Option<&EntityId>) -> String {
    let speaker = speaker.trim().to_lowercase();
    match sitting {
        Some(session) => format!("{SITTING_KEY_PREFIX}{}|speaker:{speaker}", session.0.to_hex()),
        None => speaker,
    }
}

/// One verified source a claim's strength counted: no text, the source's identity, the hash of the quoted
/// words, the revision read, when it was learnt and its variety key (`None` when the turn had no speaker).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ObservedSource {
    pub source: EntityId,
    pub quote_hash: [u8; 32],
    pub revision: [u8; 32],
    pub learned_at_ms: u64,
    pub diversity: Option<String>,
}

/// What a claim's strength row keeps: its predicate, its last activity and the sources counted, sorted by
/// `(source, quote_hash)`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StrengthObservations {
    pub predicate: String,
    pub last_activity_ms: u64,
    pub sources: Vec<ObservedSource>,
}

/// Folds newly verified sources into a claim's observations. A replay of the same (source, quote hash) counts
/// once and does not refresh the quiet clock; a new one moves the last activity to `now_ms` (never back).
/// Observations kept for another predicate are refused (the claim's identity changed).
pub fn record_verified_sources(
    kept: Option<StrengthObservations>,
    predicate: &str,
    incoming: Vec<ObservedSource>,
    now_ms: u64,
) -> Result<StrengthObservations, StrengthRefusal> {
    if incoming.len() > SOURCES_PER_CALL_AT_MOST {
        return Err(StrengthRefusal::TooManySources { at_most: SOURCES_PER_CALL_AT_MOST });
    }
    let mut obs = kept.unwrap_or_else(|| StrengthObservations { predicate: predicate.to_owned(), last_activity_ms: now_ms, sources: Vec::new() });
    if obs.predicate != predicate {
        return Err(StrengthRefusal::PredicateChanged);
    }
    let mut seen: BTreeSet<(EntityId, [u8; 32])> = obs.sources.iter().map(|s| (s.source, s.quote_hash)).collect();
    for source in incoming {
        if !seen.insert((source.source, source.quote_hash)) {
            continue;
        }
        if obs.sources.len() >= SOURCES_PER_CLAIM_AT_MOST {
            return Err(StrengthRefusal::TooManySources { at_most: SOURCES_PER_CLAIM_AT_MOST });
        }
        obs.sources.push(source);
        obs.last_activity_ms = obs.last_activity_ms.max(now_ms);
    }
    obs.sources.sort_by_key(|s| (s.source, s.quote_hash));
    Ok(obs)
}

/// A deliberate restore starts a fresh quiet window, so the next pass does not archive it again.
pub fn restart_quiet_window(obs: &mut StrengthObservations, restored_at_ms: u64) {
    obs.last_activity_ms = restored_at_ms;
}

/// The facts the archive's fence reads about one claim, gathered by the caller from Memory's rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArchiveCandidate {
    /// The claim's source label is "generated" and its producer is the caller.
    pub own_generated: bool,
    pub active: bool,
    /// Approved, or approved by rule at birth.
    pub approved: bool,
    /// Every critical confirmation on it is settled.
    pub confirmations_settled: bool,
    /// An ask about it waits for an answer.
    pub ask_pending: bool,
    pub learned_at_ms: u64,
    /// From its strength row; `None` when it has none.
    pub last_activity_ms: Option<u64>,
}

/// Why the fence keeps a claim; the first that holds, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFence {
    NotOwnGenerated,
    NotActive,
    NotApproved,
    ConfirmOpen,
    AskPending,
    /// It gained evidence, or was learnt, within the quiet window (or its moment is after `now_ms`).
    NotQuiet,
}

/// `None` when the claim may be archived at `now_ms` under `policy`, else the first reason it may not.
pub fn archive_fence(c: &ArchiveCandidate, now_ms: u64, policy: &ArchivePolicy) -> Option<ArchiveFence> {
    let last_change = c.last_activity_ms.unwrap_or(0).max(c.learned_at_ms);
    [
        (!c.own_generated, ArchiveFence::NotOwnGenerated),
        (!c.active, ArchiveFence::NotActive),
        (!c.approved, ArchiveFence::NotApproved),
        (!c.confirmations_settled, ArchiveFence::ConfirmOpen),
        (c.ask_pending, ArchiveFence::AskPending),
        (now_ms < last_change || now_ms - last_change < policy.quiet_ms, ArchiveFence::NotQuiet),
    ]
    .into_iter()
    .find_map(|(holds, fence)| holds.then_some(fence))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400_000;
    fn policy() -> ArchivePolicy {
        ArchivePolicy { archive_below: 0.4, quiet_ms: 30 * DAY }
    }
    fn source(seed: &[u8], hash: u8) -> ObservedSource {
        ObservedSource { source: EntityId::of(&[seed]), quote_hash: [hash; 32], revision: [0; 32], learned_at_ms: 1, diversity: None }
    }
    fn quiet_own_claim() -> ArchiveCandidate {
        ArchiveCandidate { own_generated: true, active: true, approved: true, confirmations_settled: true, ask_pending: false, learned_at_ms: 0, last_activity_ms: Some(DAY) }
    }

    #[test]
    fn the_score_is_the_weighted_sum_and_the_type_weight_must_lead() {
        let s = StrengthSignals { type_prior: 1.0, frequency: 0.5, recency: 0.0, diversity: 1.0 };
        let score = strength_score(s, &StrengthWeights::default()).unwrap();
        assert!((score - (0.7 + 0.05 + 0.1)).abs() < 1e-12);
        let flat = StrengthWeights { type_prior: 0.3, frequency: 0.1, recency: 0.1, diversity: 0.1 };
        assert_eq!(strength_score(s, &flat), Err(StrengthRefusal::WeightsInvalid));
        assert_eq!(strength_score(StrengthSignals { recency: f64::NAN, ..s }, &StrengthWeights::default()), Err(StrengthRefusal::SignalOutsideUnit));
    }

    #[test]
    fn signals_cap_at_one_and_age_lowers_only_recency() {
        let scales = StrengthScales { type_priors: [("person.name".to_owned(), 0.9)].into(), default_type_prior: 0.5, frequency_scale: 4, diversity_scale: 2, recency_window_ms: 10 * DAY };
        let fresh = signals_from_evidence("person.name", 8, 100 * DAY, 1, 100 * DAY, &scales).unwrap();
        assert_eq!(fresh, StrengthSignals { type_prior: 0.9, frequency: 1.0, recency: 1.0, diversity: 0.5 });
        let old = signals_from_evidence("other", 2, 0, 9, 100 * DAY, &scales).unwrap();
        assert_eq!(old, StrengthSignals { type_prior: 0.5, frequency: 0.5, recency: 0.0, diversity: 1.0 });
        assert_eq!(signals_from_evidence("x", 1, 0, 0, 0, &StrengthScales { frequency_scale: 0, ..scales }), Err(StrengthRefusal::ScalesInvalid));
    }

    /// FIX 395: one key per (sitting, speaker); a turn of no sitting keeps its bare speaker.
    #[test]
    fn fix_395_one_variety_key_per_sitting_and_speaker() {
        let (s1, s2) = (EntityId::of(&[b"s1"]), EntityId::of(&[b"s2"]));
        assert_ne!(turn_diversity_key("Ana", Some(&s1)), turn_diversity_key("Ana", Some(&s2)));
        assert_ne!(turn_diversity_key("Ana", Some(&s1)), turn_diversity_key("Ben", Some(&s1)));
        assert_eq!(turn_diversity_key(" Ana ", Some(&s1)), turn_diversity_key("ana", Some(&s1)));
        assert_eq!(turn_diversity_key(" Ana ", None), "ana");
        assert!(turn_diversity_key("ana", Some(&s1)).starts_with("session:"));
    }

    #[test]
    fn the_same_source_and_quote_count_once_and_a_replay_does_not_refresh_the_quiet_clock() {
        let first = record_verified_sources(None, "p.x", vec![source(b"a", 1), source(b"a", 1), source(b"b", 1)], 10).unwrap();
        assert_eq!((first.sources.len(), first.last_activity_ms), (2, 10));
        let replay = record_verified_sources(Some(first.clone()), "p.x", vec![source(b"b", 1)], 99).unwrap();
        assert_eq!(replay, first);
        let more = record_verified_sources(Some(first), "p.x", vec![source(b"a", 2)], 99).unwrap();
        assert_eq!((more.sources.len(), more.last_activity_ms), (3, 99));
        assert!(more.sources.windows(2).all(|w| (w[0].source, w[0].quote_hash) < (w[1].source, w[1].quote_hash)));
        assert_eq!(record_verified_sources(Some(more), "p.y", vec![], 100), Err(StrengthRefusal::PredicateChanged));
    }

    /// Only the caller's own generated claim, live, approved, with nothing pending and quiet, may go; the
    /// first reason that holds is named, in the old order.
    #[test]
    fn the_archive_fence_keeps_all_but_a_quiet_own_generated_approved_claim() {
        let now = 40 * DAY;
        assert_eq!(archive_fence(&quiet_own_claim(), now, &policy()), None);
        let stated = ArchiveCandidate { own_generated: false, active: false, ..quiet_own_claim() };
        assert_eq!(archive_fence(&stated, now, &policy()), Some(ArchiveFence::NotOwnGenerated));
        assert_eq!(archive_fence(&ArchiveCandidate { active: false, ..quiet_own_claim() }, now, &policy()), Some(ArchiveFence::NotActive));
        assert_eq!(archive_fence(&ArchiveCandidate { approved: false, ..quiet_own_claim() }, now, &policy()), Some(ArchiveFence::NotApproved));
        assert_eq!(archive_fence(&ArchiveCandidate { confirmations_settled: false, ..quiet_own_claim() }, now, &policy()), Some(ArchiveFence::ConfirmOpen));
        assert_eq!(archive_fence(&ArchiveCandidate { ask_pending: true, ..quiet_own_claim() }, now, &policy()), Some(ArchiveFence::AskPending));
        assert_eq!(archive_fence(&quiet_own_claim(), 30 * DAY, &policy()), Some(ArchiveFence::NotQuiet));
        assert_eq!(archive_fence(&ArchiveCandidate { last_activity_ms: None, learned_at_ms: now + 1, ..quiet_own_claim() }, now, &policy()), Some(ArchiveFence::NotQuiet));
    }

    /// A restore starts a fresh quiet window: the next pass leaves the claim alone.
    #[test]
    fn a_restore_starts_a_fresh_quiet_window() {
        let mut obs = record_verified_sources(None, "p.x", vec![source(b"a", 1)], DAY).unwrap();
        let now = 40 * DAY;
        restart_quiet_window(&mut obs, now);
        let candidate = ArchiveCandidate { last_activity_ms: Some(obs.last_activity_ms), ..quiet_own_claim() };
        assert_eq!(archive_fence(&candidate, now + DAY, &policy()), Some(ArchiveFence::NotQuiet));
    }

    #[test]
    fn only_a_score_strictly_below_the_floor_is_offered() {
        assert!(offered_to_archive(0.399, &policy()) && !offered_to_archive(0.4, &policy()));
        assert_eq!(check_archive_policy(&ArchivePolicy { quiet_ms: 0, ..policy() }), Err(StrengthRefusal::ArchivePolicyInvalid));
        assert_eq!(check_archive_policy(&ArchivePolicy { archive_below: 1.5, ..policy() }), Err(StrengthRefusal::ArchivePolicyInvalid));
    }

    #[test]
    fn only_the_four_named_signals_enter() {
        let named: BTreeMap<String, f64> = [("type_prior", 0.5), ("surprise", 1.0), ("recency", 0.25)].iter().map(|(k, v)| ((*k).to_owned(), *v)).collect();
        assert_eq!(signals_from_named(&named), StrengthSignals { type_prior: 0.5, frequency: 0.0, recency: 0.25, diversity: 0.0 });
    }
}
