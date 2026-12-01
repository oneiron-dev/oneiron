//! The pure sums of the pack: values in, values out. Each rule names the old file it keeps.

use crate::forms::{ClaimVadRow, CopingValue, RateOutcome, Standing, Vad, Way, WayOffered};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;

/// A reading on the page's scale: valence -1 to +1, arousal and dominance 0 to 1, every part finite
/// (old `oneiron-contracts/src/affect/vad.rs`, `Vad::validate`; the dropped `annotation.rs`' invariant).
/// `None` when it holds, else the part that breaks it.
pub fn out_of_range(vad: &Vad) -> Option<&'static str> {
    let within = |v: f32, lo: f32, hi: f32| v.is_finite() && (lo..=hi).contains(&v);
    if !within(vad.valence, -1.0, 1.0) {
        Some("valence")
    } else if !within(vad.arousal, 0.0, 1.0) {
        Some("arousal")
    } else if !within(vad.dominance, 0.0, 1.0) {
        Some("dominance")
    } else {
        None
    }
}

/// One evidence turn's reading, and whether it was read from text the turn no longer shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub vad: Vad,
    pub stale: bool,
}

/// The mean of readings, summed in f64 and clamped to the page's scale (old
/// `oneiron-store/src/write_envelope/claim_vad.rs`, `mean_vad`). `None` for no reading: no evidence is
/// not zero.
pub fn mean(readings: &[Vad]) -> Option<Vad> {
    if readings.is_empty() {
        return None;
    }
    let n = readings.len() as f64;
    let sum = |part: fn(&Vad) -> f32| readings.iter().map(|r| f64::from(part(r))).sum::<f64>() / n;
    Some(Vad {
        valence: (sum(|r| r.valence) as f32).clamp(-1.0, 1.0),
        arousal: (sum(|r| r.arousal) as f32).clamp(0.0, 1.0),
        dominance: (sum(|r| r.dominance) as f32).clamp(0.0, 1.0),
    })
}

/// The rating of a claim from its evidence readings: a stale reading is averaged only when no current one
/// is (FIX 10169), and a claim whose readings are all stale keeps them, marked stale (FIX 10706). Answers
/// the mean, how many readings it is of, and whether they were all stale; `None` with no reading.
pub fn rating(readings: &[Reading]) -> Option<(Vad, u32, bool)> {
    let current: Vec<Vad> = readings.iter().filter(|r| !r.stale).map(|r| r.vad).collect();
    let (used, stale) = if current.is_empty() { (readings.iter().map(|r| r.vad).collect(), true) } else { (current, false) };
    mean(&used).map(|vad| (vad, used.len() as u32, stale))
}

/// The change from one reading to the next.
pub fn delta(before: &Vad, after: &Vad) -> Vad {
    Vad { valence: after.valence - before.valence, arousal: after.arousal - before.arousal, dominance: after.dominance - before.dominance }
}

/// A way of coping helped when the mood rose, calmed or steadied (old
/// `oneiron-store/src/write_envelope/coping_outcome.rs`, `coping_delta_successful`).
pub fn coping_helped(delta: &Vad) -> bool {
    delta.valence > 0.0 || delta.arousal < 0.0 || delta.dominance > 0.0
}

/// A coping claim's value after one more outcome: the delta and the confidence are running means over
/// every outcome, the count is raised by one (old `CopingOutcomeValue::with_observation`). `None` when the
/// count would overflow.
pub fn with_outcome(old: &CopingValue, delta: Vad, confidence: u32) -> Option<CopingValue> {
    let seen = old.seen.checked_add(1)?;
    let (prior, next) = (f64::from(old.seen), f64::from(seen));
    let run = |was: f32, now: f32| ((f64::from(was) * prior + f64::from(now)) / next) as f32;
    let delta = Vad { valence: run(old.delta.valence, delta.valence), arousal: run(old.delta.arousal, delta.arousal), dominance: run(old.delta.dominance, delta.dominance) };
    let confidence = ((f64::from(old.confidence) * prior + f64::from(confidence)) / next).round() as u32;
    Some(CopingValue { way: old.way, helped: coping_helped(&delta), delta, confidence, seen, before: old.before })
}

/// The distance between two states on the three axes (the nearest-state lookup's metric: Euclidean PAD).
pub fn distance(a: &Vad, b: &Vad) -> f64 {
    let d = delta(a, b);
    (f64::from(d.valence).powi(2) + f64::from(d.arousal).powi(2) + f64::from(d.dominance).powi(2)).sqrt()
}

/// The text a coping claim's value is written as: every field, in a fixed order; the floats as their
/// exact bits so a value read back is the value written.
pub fn coping_text(v: &CopingValue) -> String {
    format!(
        "way={:?} dv={:08x} da={:08x} dd={:08x} confidence={} helped={} seen={} bv={:08x} ba={:08x} bd={:08x}",
        v.way,
        v.delta.valence.to_bits(),
        v.delta.arousal.to_bits(),
        v.delta.dominance.to_bits(),
        v.confidence,
        v.helped,
        v.seen,
        v.before.valence.to_bits(),
        v.before.arousal.to_bits(),
        v.before.dominance.to_bits()
    )
}

/// The value back from [`coping_text`]; `None` for any other text.
pub fn coping_of_text(text: &str) -> Option<CopingValue> {
    const NAMES: [&str; 10] = ["way", "dv", "da", "dd", "confidence", "helped", "seen", "bv", "ba", "bd"];
    let fields: Vec<&str> = text.split(' ').zip(NAMES).map(|(f, name)| f.strip_prefix(name)?.strip_prefix('=')).collect::<Option<_>>()?;
    if fields.len() != NAMES.len() {
        return None;
    }
    let bits = |i: usize| u32::from_str_radix(fields[i], 16).ok().map(f32::from_bits);
    let value = CopingValue {
        way: Way::ALL.into_iter().find(|w| format!("{w:?}") == fields[0])?,
        delta: Vad { valence: bits(1)?, arousal: bits(2)?, dominance: bits(3)? },
        confidence: fields[4].parse().ok()?,
        helped: fields[5].parse().ok()?,
        seen: fields[6].parse().ok()?,
        before: Vad { valence: bits(7)?, arousal: bits(8)?, dominance: bits(9)? },
    };
    (coping_text(&value) == text).then_some(value)
}

/// A live coping claim, as the lookup ranks it.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub claim: RowKey,
    pub learned_at: Moment,
    pub value: CopingValue,
}

/// The lookup's answer (old `memory/coping_lookup.rs`): the outcomes nearest the current state first, then
/// the ones that helped, then the newest, then the most confident, then by claim (`nearest_then_ranked`);
/// when the outcomes seen in all are fewer than `cold_start`, the six general ways follow at `prior`.
pub fn offered_ways(current: &Vad, mut heads: Vec<Head>, cold_start: i64, prior: i64) -> Vec<WayOffered> {
    let observed: u64 = heads.iter().map(|h| u64::from(h.value.seen)).sum();
    heads.sort_by(|a, b| {
        distance(current, &a.value.before)
            .total_cmp(&distance(current, &b.value.before))
            .then_with(|| b.value.helped.cmp(&a.value.helped))
            .then_with(|| b.learned_at.cmp(&a.learned_at))
            .then_with(|| b.value.confidence.cmp(&a.value.confidence))
            .then_with(|| a.claim.cmp(&b.claim))
    });
    let mut ways: Vec<WayOffered> = heads
        .into_iter()
        .map(|h| WayOffered { way: h.value.way, confidence: h.value.confidence, seen: h.value.seen, general: false, claim: Some(h.claim) })
        .collect();
    if i128::from(observed) < i128::from(cold_start) {
        let confidence = u32::try_from(prior.clamp(0, 1000)).unwrap_or(0);
        ways.extend(Way::ALL.into_iter().map(|way| WayOffered { way, confidence, seen: 0, general: true, claim: None }));
    }
    ways
}

/// What a new rating of a claim writes, from the rows that stand: nothing when the live generation already
/// holds this value and this evidence (the old reappraisal's "unchanged"); else the next generation, live, and
/// every earlier live one again as superseded (the old rating stays in history). Pure.
pub fn plan_rating(standing: &[ClaimVadRow], claim: &RowKey, readings: &[(RowKey, Reading)], at: Moment) -> (RateOutcome, Vec<ClaimVadRow>) {
    let Some((vad, _, stale)) = rating(&readings.iter().map(|(_, r)| *r).collect::<Vec<_>>()) else {
        return (RateOutcome::NoEvidence, Vec::new());
    };
    // The evidence in the mean: the current readings, or every stale one when no current is (FIX 10169, 10706).
    let evidence: Vec<RowKey> = readings.iter().filter(|(_, r)| r.stale == stale).map(|(k, _)| k.clone()).collect();
    let live = standing.iter().filter(|r| r.standing == Standing::Live).collect::<Vec<_>>();
    if let [only] = live.as_slice()
        && only.vad == vad
        && only.evidence == evidence
        && only.stale == stale
    {
        return (RateOutcome::Unchanged, Vec::new());
    }
    let generation = standing.iter().map(|r| r.generation).max().unwrap_or(0) + 1;
    let mut writes: Vec<ClaimVadRow> = live.into_iter().map(|r| ClaimVadRow { standing: Standing::Superseded, ..r.clone() }).collect();
    writes.push(ClaimVadRow { claim: claim.clone(), generation, vad, evidence, stale, made_at: at, standing: Standing::Live });
    (RateOutcome::Rated, writes)
}

/// The state's affect part, in thousandths: the window's mean reading folded to one unit number,
/// ((valence + 1) / 2 + arousal + dominance) / 3 (old `affect/state_index.rs`, `ModeGateInputs::affect`). `None`
/// with no reading: a state needs a reading (old: "state index needs a VAD turn").
pub fn affect_part(readings: &[Vad]) -> Option<u32> {
    let m = mean(readings)?;
    let unit = ((f64::from(m.valence) + 1.0) / 2.0 + f64::from(m.arousal) + f64::from(m.dominance)) / 3.0;
    Some((unit.clamp(0.0, 1.0) * 1000.0).round() as u32)
}

/// The composite of the three parts (affect, goal velocity, engagement), each in thousandths, joined by the weights
/// of `affect.state.weights` (thousandths; the old code: equal thirds). A part above 1000 is no unit number (the old
/// "signal must be a unit float"): `None`. Weights that are all zero or negative join nothing: `None`.
pub fn composite(parts: [u32; 3], weights: [i64; 3]) -> Option<u32> {
    if parts.iter().any(|p| *p > 1000) {
        return None;
    }
    let total: i64 = weights.iter().map(|w| (*w).max(0)).sum();
    if total == 0 {
        return None;
    }
    let sum: i64 = parts.iter().zip(weights).map(|(p, w)| i64::from(*p) * w.max(0)).sum();
    Some(((sum + total / 2) / total) as u32)
}
