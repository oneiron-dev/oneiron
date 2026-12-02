//! The pure sums of the pack: values in, values out. Each rule names the old file it keeps.

use crate::forms::{ClaimVadRow, CopingValue, RateOutcome, Standing, Vad, Way, WayOffered};
use crate::words;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody};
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

/// A claim a rating may stand on, and a coping claim that is offered, counted and updated: approved and still
/// believed (old `claim_consolidatable`). One that waits for approval or was rejected, replaced or withdrawn is not.
pub fn ratable(claim: &ClaimBody, at: Moment) -> bool {
    claim.approval == ApprovalState::Approved && claim.belief == BeliefState::Believed && claim.believed_at(at)
}

/// One turn's reading, whether it was read from text the turn no longer shows, and when it was taken (a reading
/// by hand: when it was written; the tagger's: when it observed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub vad: Vad,
    pub stale: bool,
    pub at: Moment,
}

/// The two readings of a coping outcome are of two turns, the baseline's taken no later than the later turn's,
/// and none taken after `now` (old `oneiron/src/affect/coping.rs`: "ordered, non-future turns").
pub fn ordered(before: (&RowKey, &Reading), after: (&RowKey, &Reading), now: Moment) -> bool {
    before.0 != after.0 && before.1.at <= after.1.at && after.1.at <= now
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
    Some(CopingValue { way: old.way, helped: coping_helped(&delta), delta, confidence, seen, baseline: old.baseline.clone() })
}

/// The distance between two states on the three axes (the nearest-state lookup's metric: Euclidean PAD).
pub fn distance(a: &Vad, b: &Vad) -> f64 {
    let d = delta(a, b);
    (f64::from(d.valence).powi(2) + f64::from(d.arousal).powi(2) + f64::from(d.dominance).powi(2)).sqrt()
}

/// The ceiling in code on the bytes of a coping claim's text that is parsed: it keeps the process alive, no policy.
pub const MAX_COPING_TEXT: usize = 4_096;

/// The most a confidence may be, in thousandths (the old door: finite in [0, 1]).
pub const FULL_CONFIDENCE: u32 = 1000;

/// The text a coping claim's value is written as, which a person reads at an approval: every field by its name, in
/// a fixed order, the numbers in plain decimal (the shortest that reads back to the same value); the baseline turn
/// last, as the hex of its key. NAMES: `way=<Way> valence=<f32> arousal=<f32> dominance=<f32> confidence=<0..1000>
/// helped=<bool> seen=<u32> baseline=<hex of the postcard bytes of the turn's RowKey>`, one space between fields.
pub fn coping_text(v: &CopingValue) -> String {
    let baseline: String = postcard::to_allocvec(&v.baseline).expect("plain data").iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "way={:?} valence={} arousal={} dominance={} confidence={} helped={} seen={} baseline={baseline}",
        v.way, v.delta.valence, v.delta.arousal, v.delta.dominance, v.confidence, v.helped, v.seen
    )
}

/// The value back from [`coping_text`]. Refused with the word `affect.coping_text_out_of_range` for a text over
/// [`MAX_COPING_TEXT`] bytes (read no further), a change that is NaN or infinite, or a confidence over
/// [`FULL_CONFIDENCE`]; with `affect.not_coping` for any other text that is not of the form.
pub fn coping_of_text(text: &str) -> Result<CopingValue, Name> {
    const NAMES: [&str; 8] = ["way", "valence", "arousal", "dominance", "confidence", "helped", "seen", "baseline"];
    if text.len() > MAX_COPING_TEXT {
        return Err(words::COPING_TEXT_OUT_OF_RANGE);
    }
    let value = coping_fields(text, &NAMES).ok_or(words::NOT_COPING)?;
    let finite = [value.delta.valence, value.delta.arousal, value.delta.dominance].iter().all(|n| n.is_finite());
    if !finite || value.confidence > FULL_CONFIDENCE {
        return Err(words::COPING_TEXT_OUT_OF_RANGE);
    }
    (coping_text(&value) == text).then_some(value).ok_or(words::NOT_COPING)
}

/// The fields of a coping text, read by their names in order; `None` for any text of another shape.
fn coping_fields(text: &str, names: &[&str; 8]) -> Option<CopingValue> {
    let fields: Vec<&str> = text.split(' ').zip(names).map(|(f, name)| f.strip_prefix(name)?.strip_prefix('=')).collect::<Option<_>>()?;
    if fields.len() != names.len() || !fields[7].is_ascii() {
        return None;
    }
    let key: Vec<u8> = fields[7].as_bytes().chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect::<Option<_>>()?;
    Some(CopingValue {
        way: Way::ALL.into_iter().find(|w| format!("{w:?}") == fields[0])?,
        delta: Vad { valence: fields[1].parse().ok()?, arousal: fields[2].parse().ok()?, dominance: fields[3].parse().ok()? },
        confidence: fields[4].parse().ok()?,
        helped: fields[5].parse().ok()?,
        seen: fields[6].parse().ok()?,
        baseline: postcard::from_bytes(&key).ok()?,
    })
}

/// A live coping claim, as the lookup ranks it.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub claim: RowKey,
    pub learned_at: Moment,
    pub value: CopingValue,
    /// The reading of the claim's baseline turn as it stands at the lookup: the state the lookup compares by.
    pub state: Vad,
}

/// The lookup's answer (old `memory/coping_lookup.rs`): the outcomes nearest the current state first, then
/// the ones that helped, then the newest, then the most confident, then by claim (`nearest_then_ranked`);
/// when the outcomes seen in all are fewer than `cold_start`, the six general ways follow at `prior`.
pub fn offered_ways(current: &Vad, mut heads: Vec<Head>, cold_start: i64, prior: i64) -> Vec<WayOffered> {
    let observed: u64 = heads.iter().map(|h| u64::from(h.value.seen)).sum();
    heads.sort_by(|a, b| {
        distance(current, &a.state)
            .total_cmp(&distance(current, &b.state))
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
