// PORTED FROM crates/oneiron/src/voice_identity/math_keys.rs, voice_identity/storage_admission.rs (lines 358 to 589) and oneiron-server/src/voice_host/speaker_match.rs @ fc850abbb26
//! The sums of matching: one comparison door inside one space, the weighted centre of a print, the known threshold,
//! the joining of voices nobody knows, the elimination of one invitee. Values in, segments told out; no score leaves.

use crate::forms::{Calibration, SegmentHeard, SegmentTold, ToldBy};
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeSet;

/// Why a vector, a segment or a space does not hold together. Every one ends in `speaker.bad_vectors`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VectorError {
    Dimension { expected: usize, got: usize },
    NotFinite,
    /// A zero vector has no direction: it can be neither normalized nor compared.
    Zero,
    /// Two spaces: a foreign vector is an error, never a low score.
    CrossSpace,
    Invalid(&'static str),
}

pub type Result<T> = std::result::Result<T, VectorError>;

fn squared_norm(vector: &[f32]) -> f64 {
    vector.iter().map(|v| f64::from(*v) * f64::from(*v)).sum()
}

/// Refuses a vector whose length, finiteness or magnitude makes it unusable.
pub fn validate_vector(vector: &[f32], dimension: usize) -> Result<()> {
    if vector.len() != dimension {
        return Err(VectorError::Dimension { expected: dimension, got: vector.len() });
    }
    if vector.iter().any(|v| !v.is_finite()) {
        return Err(VectorError::NotFinite);
    }
    if squared_norm(vector) == 0.0 {
        return Err(VectorError::Zero);
    }
    Ok(())
}

/// The vector at unit length, validated before and after.
pub fn l2_normalize(vector: &[f32], dimension: usize) -> Result<Vec<f32>> {
    validate_vector(vector, dimension)?;
    let norm = squared_norm(vector).sqrt();
    let normalized: Vec<f32> = vector.iter().map(|v| (f64::from(*v) / norm) as f32).collect();
    validate_vector(&normalized, dimension)?;
    Ok(normalized)
}

/// The cosine of two normalized vectors of one length, clamped to -1..=1.
pub fn cosine_similarity(left: &[f32], right: &[f32]) -> Result<f32> {
    if left.len() != right.len() {
        return Err(VectorError::Dimension { expected: left.len(), got: right.len() });
    }
    let dot: f64 = left.iter().zip(right).map(|(a, b)| f64::from(*a) * f64::from(*b)).sum();
    let score = dot.clamp(-1.0, 1.0) as f32;
    if score.is_finite() { Ok(score) } else { Err(VectorError::NotFinite) }
}

/// The ONE comparison door: two vectors are compared only inside one space.
pub fn cosine_in_space(left_space: &Id, left: &[f32], right_space: &Id, right: &[f32]) -> Result<f32> {
    if left_space != right_space {
        return Err(VectorError::CrossSpace);
    }
    cosine_similarity(left, right)
}

/// The weighted centre of a print: each sample normalized, weighted by its duration, the mean normalized again.
/// The caller hands the samples in a fixed order (by sample id), so the centre does not hang on the order given.
pub fn centroid(samples: &[(&[f32], u64)], dimension: usize) -> Result<Vec<f32>> {
    let mut sum = vec![0.0_f64; dimension];
    let mut total = 0.0_f64;
    for (vector, duration_ms) in samples {
        let unit = l2_normalize(vector, dimension)?;
        let weight = *duration_ms as f64;
        for (slot, v) in sum.iter_mut().zip(&unit) {
            *slot += weight * f64::from(*v);
        }
        total += weight;
    }
    if total <= 0.0 {
        return Err(VectorError::Invalid("samples need a positive total duration"));
    }
    let mean: Vec<f32> = sum.iter().map(|v| (*v / total) as f32).collect();
    l2_normalize(&mean, dimension)
}

/// Calibrated when the samples span at least `min_languages` distinct language tags.
pub fn calibration_for<'a>(languages: impl Iterator<Item = &'a str>, min_languages: i64) -> Calibration {
    let distinct: BTreeSet<&str> = languages.collect();
    if i64::try_from(distinct.len()).unwrap_or(i64::MAX) >= min_languages { Calibration::Calibrated } else { Calibration::Collecting }
}

/// Longest session or speaker key (the old attendee ask's bound), and of every other id a caller names.
pub const MAX_SESSION_KEY_BYTES: usize = 128;
/// The ceilings of what a caller hands in (the chief's rule 5, "bound what you take in"); no Setting lifts them.
/// Old fix 10216 refused no match for its count of segments: the ceiling sits far above a day of speech cut into
/// one-second segments, and the joining still runs in bounded tiles.
pub const MAX_DIMENSION: u32 = 8_192;
pub const MAX_SEGMENTS: usize = 100_000;
pub const MAX_SAMPLES: usize = 1_024;
pub const MAX_INVITEES: usize = 1_024;
/// Longest reference to a document outside and longest name of a jurisdiction an enrolment carries.
pub const MAX_REFERENCE_BYTES: usize = 1_024;

/// A session or speaker key: non-empty, with no surrounding whitespace, at most 128 bytes.
pub fn session_key_holds(value: &str) -> bool {
    !value.trim().is_empty() && value.trim() == value && value.len() <= MAX_SESSION_KEY_BYTES
}

/// The segments of one match, admitted: distinct ids, `start_ms < end_ms`, a well-formed speaker key, every vector
/// of the space's dimension and normalized here, in the canonical order `(start_ms, segment_id)` so the same
/// segments in any order are told the same. No count of segments refuses a match (old fix 10216).
pub fn admit_segments(segments: &[SegmentHeard], dimension: usize) -> Result<Vec<SegmentHeard>> {
    if segments.len() > MAX_SEGMENTS {
        return Err(VectorError::Invalid("more segments than one match takes"));
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut admitted = Vec::with_capacity(segments.len());
    for segment in segments {
        if segment.segment_id.trim().is_empty() || segment.segment_id.len() > MAX_SESSION_KEY_BYTES {
            return Err(VectorError::Invalid("a segment id is empty or over 128 bytes"));
        }
        if !session_key_holds(&segment.speaker_key) {
            return Err(VectorError::Invalid("a speaker key must be non-empty, trimmed and at most 128 bytes"));
        }
        if !seen.insert(segment.segment_id.as_str()) {
            return Err(VectorError::Invalid("segment ids must be distinct"));
        }
        if segment.start_ms >= segment.end_ms {
            return Err(VectorError::Invalid("a segment needs start_ms < end_ms"));
        }
        let mut one = segment.clone();
        one.vector = l2_normalize(&segment.vector, dimension)?;
        admitted.push(one);
    }
    admitted.sort_by(|l, r| (l.start_ms, l.segment_id.as_str()).cmp(&(r.start_ms, r.segment_id.as_str())));
    Ok(admitted)
}

/// One print admitted as a candidate of a match: in the match's space, enrolled for its purpose, shown to the act.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub subject: Id,
    pub contact: Option<Id>,
    pub space: Id,
    /// Normalized.
    pub centroid: Vec<f32>,
    pub calibration: Calibration,
    pub generation: Id,
}

/// The highest score, the lower subject id on a tie (candidates come sorted by subject), accepted at the threshold.
pub fn best_match<'a>(space: &Id, vector: &[f32], candidates: &'a [Candidate], known: f32) -> Result<Option<&'a Candidate>> {
    let mut best: Option<(&Candidate, f32)> = None;
    for candidate in candidates {
        let score = cosine_in_space(space, vector, &candidate.space, &candidate.centroid)?;
        if best.is_none_or(|(_, b)| score > b) {
            best = Some((candidate, score));
        }
    }
    Ok(best.filter(|(_, s)| *s >= known).map(|(c, _)| c))
}

/// The one invitee left unmatched, named only when exactly one is left and exactly one unknown speaker remains;
/// ambiguity is never settled by lowering a threshold.
pub fn invite_remainder(invitees: &[Id], matched: &BTreeSet<Id>, unknown_clusters: usize) -> Option<Id> {
    let left: BTreeSet<Id> = invitees.iter().copied().filter(|a| !matched.contains(a)).collect();
    if left.len() == 1 && unknown_clusters == 1 { left.into_iter().next() } else { None }
}

/// A threshold in thousandths as the cosine it stands for.
pub fn thousandths(value: i64) -> f32 {
    value as f32 / 1000.0
}

/// What the segments a roster carries from its earlier runs already settle for a telling: the people placed (by a
/// print or by an invitation) and the unknown speakers that stand. A match outside a roster carries nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carried {
    pub placed: BTreeSet<Id>,
    pub unknown: BTreeSet<String>,
}

/// Tells every admitted segment: a print at or above `known`; else joined with the other unknown voices at `link`
/// (single linkage over bounded tiles); a lone remaining invitee by elimination. Enrolled centres never take part
/// in the joining, and no score is in the answer. Across the runs of one roster one invitee is one speaker: a
/// person `carried` places is not left to be named again, a carried unknown speaker counts among the unknown ones,
/// and this run's unknown speakers are numbered after the carried ones.
pub fn tell(space: &Id, segments: &[SegmentHeard], candidates: &[Candidate], known: f32, link: f32, invitees: &[Id], carried: &Carried) -> Result<Vec<SegmentTold>> {
    let mut told: Vec<Option<ToldBy>> = vec![None; segments.len()];
    let mut matched: BTreeSet<Id> = carried.placed.clone();
    let mut unknown: Vec<usize> = Vec::new();
    for (index, segment) in segments.iter().enumerate() {
        match best_match(space, &segment.vector, candidates, known)? {
            Some(c) => {
                matched.insert(c.subject);
                if let Some(contact) = c.contact {
                    matched.insert(contact);
                }
                told[index] = Some(ToldBy::Print { subject: c.subject, generation: c.generation, calibration: c.calibration });
            }
            None => unknown.push(index),
        }
    }
    let vectors: Vec<&[f32]> = unknown.iter().map(|i| segments[*i].vector.as_slice()).collect();
    let clusters = crate::match_work::cluster_residual_tiles(&vectors, link)?;
    let invited = invite_remainder(invitees, &matched, clusters.len().saturating_add(carried.unknown.len()));
    let after = carried.unknown.iter().filter_map(|c| c.strip_prefix("unknown.")?.parse::<usize>().ok()).max().unwrap_or(0);
    for (cluster, members) in clusters.iter().enumerate() {
        for member in members {
            told[unknown[*member]] = Some(match invited {
                Some(attendee) => ToldBy::Invitation { attendee },
                None => ToldBy::Unknown { cluster: format!("unknown.{}", after.saturating_add(cluster).saturating_add(1)) },
            });
        }
    }
    segments
        .iter()
        .zip(told)
        .map(|(s, t)| {
            let told = t.ok_or(VectorError::Invalid("a segment was not told"))?;
            Ok(SegmentTold { segment_id: s.segment_id.clone(), speaker_key: s.speaker_key.clone(), start_ms: s.start_ms, end_ms: s.end_ms, told })
        })
        .collect()
}
