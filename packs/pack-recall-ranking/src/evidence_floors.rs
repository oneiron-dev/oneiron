// PORTED FROM crates/oneiron/src/pipeline/budget.rs @ fc850abbb26
// lines 371 to 627, with the floors of crates/oneiron/src/vault/vector_evidence.rs (lines 1 to 45) and of
// crates/oneiron-base/src/config.rs (lines 255 to 297).
//! Whether a reply abstains before hydration (old RET-01): the question is malformed text, or every vector
//! score lies under its own space's and kind's floor with no word hit, or a space's list is uniformly
//! mediocre. The check reads each index read's raw score, never the blend: a cosine means something in its
//! own space only. A space with neither a calibration nor an applicable Setting has no floors:
//! no score there withholds anything.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

/// The smallest top score a gap ratio divides by.
const SCORE_GAP_EPSILON: f32 = f32::EPSILON;

/// The two floors of one space and kind: under `floor`, with no word hit, a score is no evidence; at or
/// above `strong` a score passes its space whatever the gap.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EvidenceFloors {
    pub floor: f32,
    pub strong: f32,
}

impl Default for EvidenceFloors {
    /// The pair measured for the old engine's own embedder, and for no other space: so it is no default of the
    /// Setting `recall.floor`, but what a vault that reads by that embedder sets for its space.
    fn default() -> Self {
        Self {
            floor: 0.3,
            strong: 0.5,
        }
    }
}

/// Floors that would admit what the check exists to withhold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloorsOutOfRange {
    pub floor: f32,
    pub strong: f32,
}

impl EvidenceFloors {
    /// Both are cosine similarities: each must lie in `0..=1` and a strong match is no weaker than the
    /// floor. Anything else, or not a number, is refused, never clamped.
    pub fn checked(floor: f32, strong: f32) -> Result<Self, FloorsOutOfRange> {
        let in_range = |value: f32| value.is_finite() && (0.0..=1.0).contains(&value);
        if !in_range(floor) || !in_range(strong) || floor > strong {
            return Err(FloorsOutOfRange { floor, strong });
        }
        Ok(Self { floor, strong })
    }
}

/// The floors the check reads, as far as anybody set them: a pair for one kind in one embedding space, a pair
/// for a whole space, and one for every space with none of its own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NoMatchFloors {
    /// For every space with no pair of its own. `None`: such a space has no floors.
    pub pair: Option<EvidenceFloors>,
    /// By embedding space, for every kind in it.
    pub by_space: BTreeMap<String, EvidenceFloors>,
    /// By embedding space, then by kind.
    pub keyed: BTreeMap<String, BTreeMap<String, EvidenceFloors>>,
}

impl NoMatchFloors {
    /// Fill only a missing space entry for this search. Both the gap test and the
    /// per-row cut then see kind > space > calibration > default > no floor.
    pub(crate) fn with_probe(
        &self,
        space: &str,
        probe: impl FnOnce() -> Option<EvidenceFloors>,
    ) -> std::borrow::Cow<'_, Self> {
        use std::borrow::Cow;
        if space.is_empty() || self.by_space.contains_key(space) {
            return Cow::Borrowed(self);
        }
        let Some(pair) = probe() else {
            return Cow::Borrowed(self);
        };
        let mut floors = self.clone();
        floors.by_space.insert(space.to_owned(), pair);
        Cow::Owned(floors)
    }

    /// The floors a score in `space` for a row of `kind` is judged by. `None`: nobody measured what a score is
    /// worth there, and it is judged by none.
    pub fn resolve(&self, space: &str, kind: Option<&str>) -> Option<EvidenceFloors> {
        self.media_space_floors(space, None, kind)
    }

    /// Whether some kind in `space` has floors of its own, so a score's kind must be known to judge it.
    pub fn keys_space(&self, space: &str) -> bool {
        self.keyed.contains_key(space)
    }

    /// The floors of a declared space's raw cosine: the pair set for that kind there, then the one set for the
    /// whole space, then the space's own declared floors, then the pair of every space with none of its own.
    pub fn media_space_floors(
        &self,
        space: &str,
        declared: Option<EvidenceFloors>,
        kind: Option<&str>,
    ) -> Option<EvidenceFloors> {
        kind.and_then(|kind| self.keyed.get(space)?.get(kind))
            .or_else(|| self.by_space.get(space))
            .copied()
            .or(declared)
            .or(self.pair)
    }
}

/// One raw vector score: the space it was scored in and the row's kind pick its floors, unless `floors`
/// were resolved already (a declared space's).
#[derive(Debug, Clone, Copy)]
pub struct VectorEvidence<'a> {
    pub space: &'a str,
    pub kind: Option<&'a str>,
    pub score: f32,
    pub floors: Option<EvidenceFloors>,
}

impl VectorEvidence<'_> {
    fn floors(&self, floors: &NoMatchFloors) -> Option<EvidenceFloors> {
        self.floors.or_else(|| floors.resolve(self.space, self.kind))
    }
}

/// Which index read gave a score.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScoreSource {
    Words,
    Vector,
    /// The vector of the model-written second question: the question's own space.
    SecondQuestion,
    Other,
}

/// One index read's raw score of a row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RawScore {
    pub source: ScoreSource,
    pub score: f32,
}

/// One declared space's hit under that space's floor.
#[derive(Debug, Clone, PartialEq)]
pub struct WeakSpaceHit<I> {
    pub row: I,
    pub space: String,
    pub floors: EvidenceFloors,
    pub score: f32,
}

/// What the reads of declared spaces found: the hits at or above their space's floor, each of which keeps
/// the reply, and those under it.
#[derive(Debug, Clone)]
pub struct SpaceEvidence<I> {
    pub kept: HashSet<I>,
    pub weak: Vec<WeakSpaceHit<I>>,
}

impl<I> Default for SpaceEvidence<I> {
    fn default() -> Self {
        Self {
            kept: HashSet::new(),
            weak: Vec::new(),
        }
    }
}

/// The question as the check sees it, and the numbers of the Settings it reads.
#[derive(Debug, Clone, Copy)]
pub struct AbstainQuestion<'a> {
    pub text: Option<&'a str>,
    pub has_vector: bool,
    /// The vault's own index space.
    pub space: &'a str,
    /// A run of this many equal characters with no space between makes the text anomalous.
    pub anomalous_repeat_run: usize,
    pub min_gap_ratio: f32,
}

/// The default run of equal characters that makes a question anomalous.
pub const ANOMALOUS_REPEAT_RUN: usize = 32;
/// The default smallest gap, `(top - next) / top`, of a space's list that is not uniformly mediocre.
pub const MIN_VECTOR_SCORE_GAP_RATIO: f32 = 0.1;

/// Whether a reply withholds every candidate before hydration. `candidates` are the scored rows in order;
/// `raw_scores` gives each its index reads' raw scores; `kind_of` names a row's kind, asked only when the
/// vault's space keys its floors by kind. A candidate among `space_evidence.kept` keeps the reply whatever
/// the other lists hold; a candidate's weak declared-space hits join the vector tests as their own space's
/// list, and a declared space that answered counts as a vector question.
pub fn reply_abstains<'a, I: Eq + Hash>(
    candidates: &[I],
    raw_scores: &HashMap<I, Vec<RawScore>>,
    space_evidence: &'a SpaceEvidence<I>,
    question: AbstainQuestion<'a>,
    floors: &NoMatchFloors,
    kind_of: impl Fn(&I) -> Option<&'a str>,
) -> bool {
    if question
        .text
        .is_some_and(|text| text_is_anomalous(text, question.anomalous_repeat_run))
    {
        return true;
    }
    if candidates.is_empty() {
        return false;
    }
    if candidates.iter().any(|row| space_evidence.kept.contains(row)) {
        return false;
    }
    let keyed = floors.keys_space(question.space);
    let mut has_word_hit = false;
    let mut evidence = Vec::new();
    for row in candidates {
        let Some(scores) = raw_scores.get(row) else {
            continue;
        };
        for raw in scores {
            match raw.source {
                ScoreSource::Words => has_word_hit = true,
                ScoreSource::Vector | ScoreSource::SecondQuestion => evidence.push(VectorEvidence {
                    space: question.space,
                    kind: if keyed { kind_of(row) } else { None },
                    score: raw.score,
                    floors: None,
                }),
                ScoreSource::Other => {}
            }
        }
    }
    let candidates: HashSet<&I> = candidates.iter().collect();
    evidence.extend(
        space_evidence
            .weak
            .iter()
            .filter(|weak| candidates.contains(&weak.row))
            .map(|weak| VectorEvidence {
                space: &weak.space,
                kind: None,
                score: weak.score,
                floors: Some(weak.floors),
            }),
    );
    vector_evidence_abstains(
        question.text.is_some(),
        question.has_vector || !space_evidence.weak.is_empty(),
        has_word_hit,
        &mut evidence,
        floors,
        question.min_gap_ratio,
    )
}

/// The two vector tests. No match: with both a text and a vector question and no word hit, every score
/// lies under its own space's and kind's floor (a vector-only reply is not refused for being low). Poor
/// gap: some space's list is uniformly mediocre and none passes. A score with no floors lies under none, and
/// the list it stands in is never the poor one.
pub fn vector_evidence_abstains(
    has_text_question: bool,
    has_vector_question: bool,
    has_word_hit: bool,
    evidence: &mut [VectorEvidence<'_>],
    floors: &NoMatchFloors,
    min_gap_ratio: f32,
) -> bool {
    let no_word_and_low_vector = has_text_question
        && has_vector_question
        && !has_word_hit
        && !evidence.is_empty()
        && evidence.iter().all(|scored| {
            let low = |pair: EvidenceFloors| !scored.score.is_finite() || scored.score < pair.floor;
            scored.floors(floors).is_some_and(low)
        });
    no_word_and_low_vector || vector_score_gaps_are_poor(evidence, floors, min_gap_ratio)
}

/// Malformed or degenerate text: a control character other than a newline, a return or a tab, or a run of
/// `repeat_run` equal characters with no white space between.
pub fn text_is_anomalous(text: &str, repeat_run: usize) -> bool {
    let mut previous = None;
    let mut repeated = 0_usize;
    for character in text.chars() {
        if character.is_control() && !matches!(character, '\n' | '\r' | '\t') {
            return true;
        }
        if character.is_whitespace() {
            previous = None;
            repeated = 0;
            continue;
        }
        if previous == Some(character) {
            repeated += 1;
            if repeated >= repeat_run {
                return true;
            }
        } else {
            previous = Some(character);
            repeated = 1;
        }
    }
    false
}

/// A gap means something only within one space's raw list. Any finite score at or above its own strong
/// floor passes its space; the reply abstains when some space is poor and none passes; a space with one
/// score is neither, unless that score is strong. A space that holds a score with no floors is never poor:
/// nobody measured what a gap means there.
fn vector_score_gaps_are_poor(
    evidence: &mut [VectorEvidence<'_>],
    floors: &NoMatchFloors,
    min_gap_ratio: f32,
) -> bool {
    evidence.sort_unstable_by(|left, right| {
        left.space
            .cmp(right.space)
            .then_with(|| right.score.total_cmp(&left.score))
    });
    let measured = |scored: &VectorEvidence<'_>| scored.floors(floors).is_some();
    let mut poor = false;
    for list in evidence.chunk_by(|left, right| left.space == right.space) {
        match vector_score_gap_is_poor(list, floors, min_gap_ratio) {
            Some(true) => poor |= list.iter().all(measured),
            Some(false) => return false,
            None => {}
        }
    }
    poor
}

/// One space's verdict over its scores, best first: poor, passes, or too few scores to say.
fn vector_score_gap_is_poor(
    list: &[VectorEvidence<'_>],
    floors: &NoMatchFloors,
    min_gap_ratio: f32,
) -> Option<bool> {
    let strong = |scored: &VectorEvidence<'_>| {
        let reaches = |pair: EvidenceFloors| scored.score >= pair.strong;
        scored.score.is_finite() && scored.floors(floors).is_some_and(reaches)
    };
    let top = list.first()?;
    let Some(next) = list.get(1) else {
        return strong(top).then_some(false);
    };
    let (top, next) = (top.score, next.score);
    if !top.is_finite() || !next.is_finite() || top <= 0.0 {
        return Some(true);
    }
    if list.iter().any(strong) {
        return Some(false);
    }
    let gap_ratio = (top - next) / top.max(SCORE_GAP_EPSILON);
    Some(gap_ratio < min_gap_ratio)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The old engine embedder's pair, for every space.
    fn the_old_pair() -> NoMatchFloors {
        NoMatchFloors {
            pair: Some(EvidenceFloors::default()),
            ..NoMatchFloors::default()
        }
    }

    fn question(text: Option<&str>, has_vector: bool) -> AbstainQuestion<'_> {
        AbstainQuestion {
            text,
            has_vector,
            space: "space-a",
            anomalous_repeat_run: ANOMALOUS_REPEAT_RUN,
            min_gap_ratio: MIN_VECTOR_SCORE_GAP_RATIO,
        }
    }

    fn vector(score: f32) -> RawScore {
        RawScore {
            source: ScoreSource::Vector,
            score,
        }
    }

    #[test]
    fn a_control_character_or_a_long_run_makes_the_question_anomalous() {
        assert!(text_is_anomalous("a\u{7}b", 32));
        assert!(!text_is_anomalous("line one\nline two\tand\r", 32));
        assert!(text_is_anomalous(&"x".repeat(32), 32));
        assert!(!text_is_anomalous(&"x".repeat(31), 32));
        // White space ends a run.
        assert!(!text_is_anomalous(&format!("{} {}", "x".repeat(20), "x".repeat(20)), 32));
        let rows: [u32; 0] = [];
        let raw = HashMap::new();
        assert!(reply_abstains(&rows, &raw, &SpaceEvidence::default(), question(Some("\u{0}"), false), &NoMatchFloors::default(), |_| None));
    }

    #[test]
    fn low_vector_scores_abstain_only_beside_a_text_question_with_no_word_hit() {
        let floors = the_old_pair();
        let raw = HashMap::from([(1_u32, vec![vector(0.2)]), (2, vec![vector(0.1)])]);
        let none = SpaceEvidence::default();
        assert!(reply_abstains(&[1, 2], &raw, &none, question(Some("a question"), true), &floors, |_| None));
        // Vector only: a low score is not refused for being low; one space's gap of 0.5 is not poor.
        assert!(!reply_abstains(&[1, 2], &raw, &none, question(None, true), &floors, |_| None));
        // A word hit keeps the reply.
        let mut with_words = raw.clone();
        if let Some(scores) = with_words.get_mut(&1) {
            scores.push(RawScore { source: ScoreSource::Words, score: 3.0 });
        }
        assert!(!reply_abstains(&[1, 2], &with_words, &none, question(Some("a question"), true), &floors, |_| None));
    }

    #[test]
    fn a_kept_declared_space_hit_keeps_the_reply_and_a_weak_one_is_judged_in_its_own_space() {
        let floors = the_old_pair();
        let raw = HashMap::from([(1_u32, vec![vector(0.2)])]);
        let kept = SpaceEvidence { kept: HashSet::from([1_u32]), weak: Vec::new() };
        assert!(!reply_abstains(&[1], &raw, &kept, question(Some("q"), true), &floors, |_| None));
        // A weak image hit strong in its own space's floors passes that space.
        let lenient = EvidenceFloors { floor: 0.05, strong: 0.15 };
        let weak = SpaceEvidence {
            kept: HashSet::new(),
            weak: vec![WeakSpaceHit { row: 1_u32, space: "space-image".into(), floors: lenient, score: 0.16 }],
        };
        assert!(!reply_abstains(&[1], &raw, &weak, question(None, false), &floors, |_| None));
    }

    #[test]
    fn a_uniformly_mediocre_list_abstains_and_a_strong_score_passes_its_space() {
        let floors = the_old_pair();
        let list = |scores: &[f32]| -> Vec<VectorEvidence<'static>> {
            scores.iter().map(|&score| VectorEvidence { space: "space-a", kind: None, score, floors: None }).collect()
        };
        assert!(vector_evidence_abstains(false, true, false, &mut list(&[0.40, 0.39, 0.38]), &floors, 0.1));
        assert!(!vector_evidence_abstains(false, true, false, &mut list(&[0.40, 0.20]), &floors, 0.1));
        assert!(!vector_evidence_abstains(false, true, false, &mut list(&[0.55, 0.54]), &floors, 0.1));
        // One score: neither poor nor passing unless strong.
        assert!(!vector_evidence_abstains(false, true, false, &mut list(&[0.2]), &floors, 0.1));
        // A score that is not a number makes its space poor.
        assert!(vector_evidence_abstains(false, true, false, &mut list(&[f32::NAN, 0.2]), &floors, 0.1));
    }

    /// The nearest pair judges a score: its kind's in its space, its space's, what the space declares, then the pair of
    /// every other space. Where nobody set one there is none.
    #[test]
    fn a_kind_measured_in_a_space_is_judged_by_its_own_floors() {
        let mut floors = the_old_pair();
        let measured = EvidenceFloors { floor: 0.15, strong: 0.25 };
        floors.keyed.insert("space-a".into(), BTreeMap::from([("claim".to_string(), measured)]));
        assert_eq!(floors.resolve("space-a", Some("claim")), Some(measured));
        assert_eq!(floors.resolve("space-a", Some("turn")), Some(EvidenceFloors::default()));
        assert_eq!(floors.resolve("space-b", Some("claim")), Some(EvidenceFloors::default()));
        let raw = HashMap::from([(1_u32, vec![vector(0.2)]), (2, vec![vector(0.1)])]);
        let none = SpaceEvidence::default();
        // Under the vault's pair both lie under 0.3; the claim's own floor of 0.15 keeps the first.
        assert!(!reply_abstains(&[1, 2], &raw, &none, question(Some("q"), true), &floors, |_| Some("claim")));
        assert!(reply_abstains(&[1, 2], &raw, &none, question(Some("q"), true), &floors, |_| Some("turn")));
        let declared = EvidenceFloors { floor: 0.1, strong: 0.2 };
        for (space, judged_by) in [("space-x", declared), ("space-a", measured)] {
            let found = floors.media_space_floors(space, Some(declared), Some("claim"));
            assert_eq!(found, Some(judged_by), "{space}");
        }
        let whole = EvidenceFloors {
            floor: 0.6,
            strong: 0.7,
        };
        floors.by_space.insert("space-a".into(), whole);
        for (kind, judged_by) in [("claim", measured), ("turn", whole)] {
            let found = floors.media_space_floors("space-a", Some(declared), Some(kind));
            assert_eq!(found, Some(judged_by), "{kind}");
        }
        floors.pair = None;
        assert_eq!(floors.resolve("space-b", Some("claim")), None);
    }

    proptest! {
        /// A space nobody measured never makes a reply abstain: with its scores among the evidence, whatever they
        /// are, a reply abstains only where it would have without them.
        #[test]
        fn a_space_with_no_floors_never_makes_a_reply_abstain(
            measured in scores(),
            unmeasured in scores(),
            (text, vector, word_hit) in any::<(bool, bool, bool)>(),
        ) {
            let by_space = BTreeMap::from([("measured".to_owned(), EvidenceFloors::default())]);
            let floors = NoMatchFloors {
                by_space,
                ..NoMatchFloors::default()
            };
            let of = |space: &'static str, scores: &[f32]| -> Vec<VectorEvidence<'static>> {
                let scored = |&score: &f32| VectorEvidence {
                    space,
                    kind: None,
                    score,
                    floors: None,
                };
                scores.iter().map(scored).collect()
            };
            let abstains = |mut evidence: Vec<VectorEvidence<'_>>| {
                let ratio = MIN_VECTOR_SCORE_GAP_RATIO;
                vector_evidence_abstains(text, vector, word_hit, &mut evidence, &floors, ratio)
            };
            let alone = of("measured", &measured);
            let both = [alone.clone(), of("unmeasured", &unmeasured)].concat();
            prop_assert!(!abstains(both) || abstains(alone));
        }
    }

    /// Cosines, and now and then what is none: not a number, below zero, past one.
    fn scores() -> impl Strategy<Value = Vec<f32>> {
        let score = prop_oneof![4 => 0.0_f32..1.0, 1 => proptest::num::f32::ANY];
        proptest::collection::vec(score, 0..5)
    }
}
