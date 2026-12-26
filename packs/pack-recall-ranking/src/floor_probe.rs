//! Admission probes for one retrieval embedder. The host embeds queries and documents in
//! order, each with its own role prefix. Neither the embeddings nor a model are kept here.

use crate::evidence_floors::EvidenceFloors;
use core_pack_api::base::Id;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProbePair {
    pub query: &'static str,
    pub document: &'static str,
    pub positive: bool,
}

const fn pair(query: &'static str, document: &'static str, positive: bool) -> ProbePair {
    ProbePair {
        query,
        document,
        positive,
    }
}

/// Paraphrases, then distractors (including different senses of the same word) and unrelated topics.
pub const ADMISSION_PROBE_PAIRS: &[ProbePair] = &[
    pair(
        "When does the library shut?",
        "The library closes at six.",
        true,
    ),
    pair(
        "How do I reset my password?",
        "Choose a new password with the reset link.",
        true,
    ),
    pair(
        "Where did we leave the car?",
        "We parked behind the cinema.",
        true,
    ),
    pair(
        "Can I get my money back?",
        "A refund is available on request.",
        true,
    ),
    pair(
        "What caused the outage?",
        "A power failure took the service offline.",
        true,
    ),
    pair(
        "How much is the train fare?",
        "A rail ticket costs ten euros.",
        true,
    ),
    pair(
        "When is the rent due?",
        "Rent must be paid by the first of the month.",
        true,
    ),
    pair(
        "Who looks after the garden?",
        "Mira tends the garden.",
        true,
    ),
    pair(
        "How do I keep bread fresh?",
        "Freeze the loaf to prevent it going stale.",
        true,
    ),
    pair(
        "Will it rain tomorrow?",
        "Showers are forecast for tomorrow.",
        true,
    ),
    pair(
        "Where can I see a doctor?",
        "The medical clinic is on Pine Street.",
        true,
    ),
    pair(
        "How can I cancel my booking?",
        "Use the reservation page to cancel.",
        true,
    ),
    pair(
        "Where can I open a bank account?",
        "Reeds grow on the river bank.",
        false,
    ),
    pair(
        "How do I fix my mouse wheel?",
        "A field mouse hid in the hay.",
        false,
    ),
    pair(
        "When does the train leave?",
        "Athletes train before breakfast.",
        false,
    ),
    pair(
        "How long is the flight?",
        "The stairs have one flight of steps.",
        false,
    ),
    pair(
        "How much is a concert ticket?",
        "The officer issued a parking ticket.",
        false,
    ),
    pair(
        "Is the server down?",
        "The tennis server won the point.",
        false,
    ),
    pair(
        "How do I tune a bass guitar?",
        "Bass swim near the lake shore.",
        false,
    ),
    pair(
        "What is the boiling point of water?",
        "The museum exhibits ancient coins.",
        false,
    ),
    pair(
        "Who wrote the novel?",
        "Check the tyre pressure monthly.",
        false,
    ),
    pair(
        "Where do swallows migrate?",
        "Invoices are due in thirty days.",
        false,
    ),
    pair("How do I bake a pie?", "Mars has two moons.", false),
    pair(
        "Which bus goes downtown?",
        "Copper conducts electricity.",
        false,
    ),
    pair(
        "When should I plant tomatoes?",
        "The orchestra rehearses on Fridays.",
        false,
    ),
];

/// A floor is valid only for the binding that produced its scores.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeBindingKey {
    pub space: String,
    pub model_id: String,
    pub question_prefix: String,
    pub document_prefix: String,
    #[serde(default)]
    pub fast_dims: Option<usize>,
}

impl ProbeBindingKey {
    /// The `binding` word of a vector leg is this id in hex. Parts are length-framed;
    /// no prefix width is an empty part, not the bytes of zero.
    pub fn fingerprint(&self) -> Id {
        let width = self.fast_dims.map(|n| (n as u64).to_le_bytes());
        Id::of_named(
            &crate::kinds::FLOOR_PROBE,
            &[
                self.space.as_bytes(),
                self.model_id.as_bytes(),
                self.question_prefix.as_bytes(),
                self.document_prefix.as_bytes(),
                width.as_slice().as_flattened(),
            ],
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FloorSource {
    AutoProbed,
    ModelDefFallback,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProbeStats {
    pub pos_min: f32,
    pub pos_median: f32,
    pub neg_max: f32,
    /// Nearest rank (one-based, rounded up).
    pub neg_p90: f32,
    pub neg_median: f32,
    /// Positive median minus negative median.
    pub margin: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProbeCalibration {
    pub floors: EvidenceFloors,
    pub stats: ProbeStats,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeDiagnostic {
    NonFiniteScores,
    ScoreOutOfRange,
    ZeroNormVector,
    DimensionMismatch,
    WrongProbeCount,
    CollapsedDistribution,
    InvertedDistribution,
}

/// Score the prefix with its own two L2 norms, not the norms of the full vectors.
/// Accumulate in f64 so even very large or very small finite f32 inputs can be normalized.
fn cosine(query: &[f32], doc: &[f32], width: usize) -> Result<f32, ProbeDiagnostic> {
    if !query.iter().chain(doc).all(|v| v.is_finite()) {
        return Err(ProbeDiagnostic::NonFiniteScores);
    }
    let (mut dot, mut q2, mut d2) = (0.0, 0.0, 0.0);
    for (&q, &d) in query.iter().zip(doc).take(width) {
        let (q, d) = (f64::from(q), f64::from(d));
        dot += q * d;
        q2 += q * q;
        d2 += d * d;
    }
    if q2 == 0.0 || d2 == 0.0 {
        return Err(ProbeDiagnostic::ZeroNormVector);
    }
    Ok((dot / (q2 * d2).sqrt()).clamp(-1.0, 1.0) as f32)
}

/// Each pair needs both embeddings, and all must belong to the same full-width space.
pub fn calibrate_from_embeddings(
    pairs: &[ProbePair],
    query_vecs: &[Vec<f32>],
    doc_vecs: &[Vec<f32>],
    fast_dims: Option<usize>,
) -> Result<ProbeCalibration, ProbeDiagnostic> {
    if pairs.is_empty() || query_vecs.len() != pairs.len() || doc_vecs.len() != pairs.len() {
        return Err(ProbeDiagnostic::WrongProbeCount);
    }
    let dims = query_vecs[0].len();
    let width = fast_dims.unwrap_or(dims);
    if !(1..=dims).contains(&width) || query_vecs.iter().chain(doc_vecs).any(|v| v.len() != dims) {
        return Err(ProbeDiagnostic::DimensionMismatch);
    }
    let (mut positive, mut negative) = (Vec::new(), Vec::new());
    for ((pair, query), doc) in pairs.iter().zip(query_vecs).zip(doc_vecs) {
        let scores = if pair.positive {
            &mut positive
        } else {
            &mut negative
        };
        scores.push(cosine(query, doc, width)?);
    }
    estimate_floors_from_scores(&positive, &negative)
}

/// Below five cosine hundredths between medians, the roles or prefix may be miswired.
const MIN_MEDIAN_MARGIN: f32 = 0.05;

fn median(sorted: &[f32]) -> f32 {
    let n = sorted.len();
    (sorted[(n - 1) / 2] + sorted[n / 2]) / 2.0
}

/// The weak floor is the hundredth nearest the midpoint that rejects every negative
/// and admits every positive. The strong floor is the typical positive, rounded.
pub fn estimate_floors_from_scores(
    positive_scores: &[f32],
    negative_scores: &[f32],
) -> Result<ProbeCalibration, ProbeDiagnostic> {
    use ProbeDiagnostic::*;
    if positive_scores.is_empty() || negative_scores.is_empty() {
        return Err(WrongProbeCount);
    }
    for score in positive_scores.iter().chain(negative_scores) {
        if !score.is_finite() {
            return Err(NonFiniteScores);
        }
        if !(-1.0..=1.0).contains(score) {
            return Err(ScoreOutOfRange);
        }
    }
    let (mut pos, mut neg) = (positive_scores.to_vec(), negative_scores.to_vec());
    pos.sort_unstable_by(f32::total_cmp);
    neg.sort_unstable_by(f32::total_cmp);
    let (pos_min, neg_max) = (pos[0], neg[neg.len() - 1]);
    let (pos_median, neg_median) = (median(&pos), median(&neg));
    let margin = pos_median - neg_median;
    if pos_min <= neg_max {
        return Err(InvertedDistribution);
    }
    // Disjoint ordered ranges also prove both the means and medians are ordered.
    if margin < MIN_MEDIAN_MARGIN {
        return Err(CollapsedDistribution);
    }
    let midpoint = (pos_min + neg_max) / 2.0;
    let floor = (0..=100)
        .map(|n| n as f32 / 100.0)
        .filter(|&f| neg_max < f && f <= pos_min)
        .min_by(|a, b| (a - midpoint).abs().total_cmp(&(b - midpoint).abs()))
        .ok_or(CollapsedDistribution)?;
    let strong = ((pos_median * 100.0).round() / 100.0).max(floor);
    let floors = EvidenceFloors::checked(floor, strong).map_err(|_| CollapsedDistribution)?;
    let stats = ProbeStats {
        pos_min,
        pos_median,
        neg_max,
        neg_p90: neg[neg.len() - 1 - neg.len() / 10],
        neg_median,
        margin,
    };
    Ok(ProbeCalibration { floors, stats })
}

#[cfg(test)]
mod tests {
    use super::ProbeDiagnostic::*;
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn probe_set_has_around_twenty_five_deterministic_pos_and_neg_pairs() {
        let pairs = ADMISSION_PROBE_PAIRS;
        let distinct: std::collections::BTreeSet<_> =
            pairs.iter().map(|p| (p.query, p.document)).collect();
        assert_eq!(distinct.len(), 25);
        assert_eq!(pairs.iter().filter(|p| p.positive).count(), 12);
        assert_eq!(pairs.iter().filter(|p| !p.positive).count(), 13);
        assert!(
            pairs
                .iter()
                .all(|p| !p.query.is_empty() && !p.document.is_empty())
        );
    }

    #[test]
    fn probe_calibrates_separated_distribution_and_supports_mrl_fast_dims() {
        let pairs = [ADMISSION_PROBE_PAIRS[0], ADMISSION_PROBE_PAIRS[12]];
        let queries = [vec![3.0, 0.0, 10.0], vec![2.0, 0.0, 10.0]];
        let docs = [vec![4.0, 3.0, -10.0], vec![0.0, 7.0, 10.0]];
        let score = |width| calibrate_from_embeddings(&pairs, &queries, &docs, width);
        assert_eq!(score(None), Err(InvertedDistribution));
        assert_eq!(score(Some(3)), score(None));
        let measured = score(Some(2)).unwrap();
        assert_eq!(
            measured.floors,
            EvidenceFloors {
                floor: 0.4,
                strong: 0.8
            }
        );
        assert_eq!((measured.stats.pos_min, measured.stats.neg_max), (0.8, 0.0));
        assert_eq!(score(Some(1)), Err(ZeroNormVector));
        assert_eq!(score(Some(0)), Err(DimensionMismatch));
        assert_eq!(score(Some(4)), Err(DimensionMismatch));
    }

    #[test]
    fn malformed_probes_do_not_yield_floors() {
        let pairs = ADMISSION_PROBE_PAIRS;
        let queries = vec![vec![1.0, 2.0]; pairs.len()];
        let mut docs = queries.clone();
        let score = |docs: &[Vec<f32>]| calibrate_from_embeddings(pairs, &queries, docs, Some(1));
        assert_eq!(score(&docs[1..]), Err(WrongProbeCount));
        docs[0].push(1.0);
        assert_eq!(score(&docs), Err(DimensionMismatch));
        docs[0] = vec![1.0, f32::INFINITY];
        assert_eq!(score(&docs), Err(NonFiniteScores));
        assert_eq!(
            estimate_floors_from_scores(&[f32::NAN], &[0.1]),
            Err(NonFiniteScores)
        );
        assert_eq!(
            estimate_floors_from_scores(&[1.1], &[0.1]),
            Err(ScoreOutOfRange)
        );
        assert_eq!(
            estimate_floors_from_scores(&[], &[0.1]),
            Err(WrongProbeCount)
        );
    }

    #[test]
    fn probe_rejects_collapsed_and_inverted_distributions() {
        let estimate = estimate_floors_from_scores;
        assert_eq!(estimate(&[0.51], &[0.49]), Err(CollapsedDistribution));
        assert_eq!(estimate(&[0.1], &[0.9]), Err(InvertedDistribution));
        assert_eq!(
            estimate(&[0.2, 0.9], &[0.1, 0.3]),
            Err(InvertedDistribution)
        );
        // No hundredth between the closest scores, despite the gap between medians.
        assert_eq!(
            estimate(&[0.203, 0.9], &[0.201]),
            Err(CollapsedDistribution)
        );
    }

    proptest! {
        #[test]
        fn rounded_floors_separate_the_two_classes(
            positives in prop::collection::vec(0.54_f32..=1.0, 1..16),
            negatives in prop::collection::vec(-1.0_f32..=0.48, 1..16),
        ) {
            let result = estimate_floors_from_scores(&positives, &negatives).unwrap();
            let EvidenceFloors { floor, strong } = result.floors;
            prop_assert!(negatives.iter().all(|s| *s < floor));
            prop_assert!(positives.iter().all(|s| *s >= floor));
            prop_assert!(0.0 <= floor && floor <= strong && strong <= 1.0);
            for value in [floor, strong] {
                prop_assert_eq!(value, (value * 100.0).round() / 100.0);
            }
        }
    }

    #[test]
    fn binding_swap_changes_fingerprint_for_model_prefix_and_fast_dims() {
        let key = ProbeBindingKey {
            space: "5f".into(),
            model_id: "small".into(),
            question_prefix: "query: ".into(),
            document_prefix: "passage: ".into(),
            fast_dims: None,
        };
        let first = key.fingerprint();
        assert_eq!(key.clone().fingerprint(), first);
        for changed in [
            ProbeBindingKey {
                space: "60".into(),
                ..key.clone()
            },
            ProbeBindingKey {
                model_id: "large".into(),
                ..key.clone()
            },
            ProbeBindingKey {
                question_prefix: String::new(),
                ..key.clone()
            },
            ProbeBindingKey {
                document_prefix: String::new(),
                ..key.clone()
            },
            ProbeBindingKey {
                fast_dims: Some(256),
                ..key.clone()
            },
        ] {
            assert_ne!(changed.fingerprint(), first);
        }
    }
}
