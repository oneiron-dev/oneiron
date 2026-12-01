// PORTED FROM crates/oneiron/src/rerank/affect.rs @ fc850abbb26
// lines 1 to 142, with the range check of a rating of crates/oneiron-contracts/src/affect/vad.rs (lines 20 to 95),
// the read-side stages of crates/oneiron/src/pipeline/affect.rs (lines 1 to 20 and 150 to 239) and their policy,
// crates/oneiron-store/src/config/retrieval_affect.rs (lines 1 to 90).
//! Affect in ranking, over the ratings the caller may read (read through `affect.read` by the body): two
//! scorers (a row's arousal damped under a floor, a row's closeness to the question's rating) and the
//! policy's three read-side stages (an aroused claim ages slower, a critical or aroused claim keeps a floor of
//! availability, a score tilts toward the question's rating). A row with no rating is neutral, never
//! invented. They touch the score only: a claim's confidence and salience stay as written, and nothing here
//! holds a reply back.

use std::collections::BTreeMap;

/// A rating of valence (`-1..=1`), arousal and dominance (`0..=1`).
// NAMES[affect]: the form `Vad { valence: f32, arousal: f32, dominance: f32 }` of `affect.read`'s output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rating {
    pub valence: f32,
    pub arousal: f32,
    pub dominance: f32,
}

/// Which part of a rating a refusal names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RatingPart {
    Valence,
    Arousal,
    Dominance,
}

/// A rating refused: the first part that is not a number, else the first outside its range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RatingRefused {
    pub part: RatingPart,
    pub value: f32,
}

impl Rating {
    pub const NEUTRAL: Self = Self { valence: 0.0, arousal: 0.0, dominance: 0.0 };

    pub fn checked(self) -> Result<Self, RatingRefused> {
        let parts = [
            (RatingPart::Valence, self.valence, -1.0),
            (RatingPart::Arousal, self.arousal, 0.0),
            (RatingPart::Dominance, self.dominance, 0.0),
        ];
        if let Some(&(part, value, _)) = parts.iter().find(|(_, value, _)| !value.is_finite()) {
            return Err(RatingRefused { part, value });
        }
        if let Some(&(part, value, _)) = parts.iter().find(|&&(_, value, low)| !(low..=1.0).contains(&value)) {
            return Err(RatingRefused { part, value });
        }
        Ok(self)
    }
}

/// The arousal under which a score is damped, `0..=1`. No default is hidden here: the caller hands the
/// Setting's value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArousalFloor(f32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArousalFloorOutOfRange(pub f32);

impl ArousalFloor {
    pub fn checked(value: f32) -> Result<Self, ArousalFloorOutOfRange> {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(ArousalFloorOutOfRange(value));
        }
        Ok(Self(value))
    }

    pub fn value(self) -> f32 {
        self.0
    }
}

/// Each target row's rating from the ratings of the edges that reach it (the caller passes only edges it
/// may read): the one of greatest arousal, the first of equals. A rating out of range refuses the whole.
pub fn strongest_rating_by_row<I: Ord>(
    edges: impl IntoIterator<Item = (I, Rating)>,
) -> Result<BTreeMap<I, Rating>, RatingRefused> {
    let mut ratings: BTreeMap<I, Rating> = BTreeMap::new();
    for (target, rating) in edges {
        let rating = rating.checked()?;
        let entry = ratings.entry(target).or_insert(rating);
        if rating.arousal > entry.arousal {
            *entry = rating;
        }
    }
    Ok(ratings)
}

/// Each candidate's arousal; one under the floor is damped continuously (`a * a / floor`), and at a floor
/// of zero nothing is divided.
pub fn arousal_scores<I: Ord>(candidates: &[I], ratings: &BTreeMap<I, Rating>, floor: ArousalFloor) -> Vec<f32> {
    candidates
        .iter()
        .map(|row| {
            let arousal = ratings.get(row).map_or(0.0, |rating| rating.arousal);
            if arousal < floor.0 { arousal * arousal / floor.0 } else { arousal }
        })
        .collect()
}

/// Each candidate's closeness to the question's rating: one less the mean squared distance of the three
/// parts, valence's double-width axis halved first, kept in `0..=1`.
pub fn emotion_similarity_scores<I: Ord>(query: Rating, candidates: &[I], ratings: &BTreeMap<I, Rating>) -> Vec<f32> {
    candidates
        .iter()
        .map(|row| emotion_similarity(ratings.get(row).copied().unwrap_or(Rating::NEUTRAL), query))
        .collect()
}

/// The closeness of two ratings in `0..=1`: one less the mean squared distance of the three parts, valence's
/// double-width axis halved first.
pub fn emotion_similarity(stored: Rating, query: Rating) -> f32 {
    let valence = (stored.valence - query.valence) / 2.0;
    let arousal = stored.arousal - query.arousal;
    let dominance = stored.dominance - query.dominance;
    (1.0 - (valence * valence + arousal * arousal + dominance * dominance) / 3.0).clamp(0.0, 1.0)
}

/// The most the arousal stretch of aging may be.
pub const AROUSAL_STRETCH_MAX: f32 = 4.0;
/// The most the weight of emotion congruence may be.
pub const EMOTION_WEIGHT_MAX: f32 = 0.4;
/// The default arousal at which a claim joins the availability floor.
pub const FLOOR_AROUSAL_DEFAULT: f32 = 0.7;

/// The affect policy of ranking; every stage is off by default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AffectPolicy {
    /// A live claim's half-life is multiplied by `1 + arousal_stretch × arousal`; 0 is off.
    pub arousal_stretch: f32,
    /// The least availability of a live claim that is critical or aroused; `None` is off.
    pub availability_floor: Option<f32>,
    /// The arousal at which a claim joins the floor beside a critical predicate.
    pub floor_arousal: f32,
    /// A rated row's score is multiplied by `1 + emotion_weight × (2 × similarity − 1)`; 0 is off.
    pub emotion_weight: f32,
}

impl Default for AffectPolicy {
    fn default() -> Self {
        Self { arousal_stretch: 0.0, availability_floor: None, floor_arousal: FLOOR_AROUSAL_DEFAULT, emotion_weight: 0.0 }
    }
}

/// The first number of a policy outside its range, or not a number, by name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AffectPolicyRefused {
    pub name: &'static str,
    pub value: f32,
}

impl AffectPolicy {
    /// Refuses a number outside its range, never clamps it.
    pub fn checked(self) -> Result<Self, AffectPolicyRefused> {
        let within = |value: f32, max: f32| value.is_finite() && (0.0..=max).contains(&value);
        let numbers = [
            ("arousal_stretch", self.arousal_stretch, AROUSAL_STRETCH_MAX),
            ("availability_floor", self.availability_floor.unwrap_or(0.0), 1.0),
            ("floor_arousal", self.floor_arousal, 1.0),
            ("emotion_weight", self.emotion_weight, EMOTION_WEIGHT_MAX),
        ];
        match numbers.into_iter().find(|&(_, value, max)| !within(value, max)) {
            Some((name, value, _)) => Err(AffectPolicyRefused { name, value }),
            None => Ok(self),
        }
    }

    pub fn shapes_availability(&self) -> bool {
        self.arousal_stretch > 0.0 || self.availability_floor.is_some()
    }

    /// The question's rating, when the congruence stage runs.
    pub fn congruence_query(&self, query: Option<Rating>) -> Option<Rating> {
        query.filter(|_| self.emotion_weight > 0.0)
    }
}

/// How a claim's class ages: its half-life in seconds and the floor its availability never falls under.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClassAging {
    pub half_life_secs: f64,
    pub floor: f32,
}

/// The availability of one live claim under `policy`, from the availability `derived` without an override.
/// A closed claim's zero stays zero. The arousal stretch ages the claim again on its class with a longer
/// half-life and scales `derived` by that ratio, so the class floor carries through; then the availability
/// floor holds a critical or aroused claim. Aging stays exponential; only the half-life moves.
pub fn affect_availability(
    policy: &AffectPolicy,
    derived: f32,
    aging: ClassAging,
    learned_at: u64,
    now: u64,
    arousal: Option<f32>,
    critical: bool,
) -> f32 {
    let mut factor = derived;
    if factor <= 0.0 {
        return factor;
    }
    if policy.arousal_stretch > 0.0
        && let Some(arousal) = arousal.filter(|arousal| *arousal > 0.0)
    {
        let age_secs = now.saturating_sub(learned_at) as f64;
        let floor = f64::from(aging.floor);
        let plain = 2.0_f64.powf(-age_secs / aging.half_life_secs).max(floor);
        let stretch = 1.0 + f64::from(policy.arousal_stretch) * f64::from(arousal);
        let stretched = 2.0_f64.powf(-age_secs / (aging.half_life_secs * stretch)).max(floor);
        factor = (f64::from(factor) * stretched / plain).min(1.0) as f32;
    }
    if let Some(floor) = policy.availability_floor
        && (critical || arousal.is_some_and(|arousal| arousal >= policy.floor_arousal))
    {
        factor = factor.max(floor);
    }
    factor
}

/// A rated row's congruence multiplier, `1 + weight × (2 × similarity − 1)`, in `1 − weight ..= 1 + weight`;
/// an unrated row keeps its score (no multiplier).
pub fn congruence_multiplier(stored: Option<Rating>, query: Rating, weight: f32) -> Option<f32> {
    stored.map(|stored| 1.0 + weight * (2.0 * emotion_similarity(stored, query) - 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rating(valence: f32, arousal: f32, dominance: f32) -> Rating {
        Rating { valence, arousal, dominance }
    }

    #[test]
    fn a_rating_out_of_range_or_not_a_number_is_refused_by_its_part() {
        assert!(rating(-1.0, 1.0, 0.0).checked().is_ok());
        assert_eq!(rating(-1.1, 0.5, 0.5).checked(), Err(RatingRefused { part: RatingPart::Valence, value: -1.1 }));
        assert_eq!(rating(0.0, -0.1, 0.5).checked(), Err(RatingRefused { part: RatingPart::Arousal, value: -0.1 }));
        // A part that is not a number is named before an earlier part out of range.
        assert_eq!(rating(-2.0, 0.5, f32::INFINITY).checked().map_err(|refused| refused.part), Err(RatingPart::Dominance));
        assert!(ArousalFloor::checked(1.01).is_err() && ArousalFloor::checked(f32::NAN).is_err());
    }

    #[test]
    fn the_edge_of_greatest_arousal_rates_its_target() {
        let ratings = strongest_rating_by_row([(1_u32, rating(0.1, 0.2, 0.0)), (1, rating(0.9, 0.8, 0.0)), (1, rating(-0.5, 0.8, 0.0)), (2, rating(0.0, 0.3, 0.0))]).expect("in range");
        assert_eq!(ratings[&1], rating(0.9, 0.8, 0.0));
        assert!(strongest_rating_by_row([(1_u32, rating(0.0, 2.0, 0.0))]).is_err());
    }

    #[test]
    fn arousal_under_the_floor_is_damped_and_an_unrated_row_is_neutral() {
        let ratings = BTreeMap::from([(1_u32, rating(0.0, 0.2, 0.0)), (2, rating(0.0, 0.6, 0.0))]);
        let scores = arousal_scores(&[1, 2, 3], &ratings, ArousalFloor::checked(0.4).expect("in range"));
        assert!((scores[0] - 0.1).abs() < 1e-6);
        assert_eq!(&scores[1..], &[0.6, 0.0]);
        assert_eq!(arousal_scores(&[1], &ratings, ArousalFloor::checked(0.0).expect("in range")), vec![0.2]);
    }

    #[test]
    fn an_aroused_claim_ages_slower_and_a_critical_one_keeps_the_floor() {
        let day = 86_400_u64;
        let aging = ClassAging { half_life_secs: 28.0 * 86_400.0, floor: 0.05 };
        let derived = 0.25_f32; // two half-lives old
        let off = AffectPolicy::default();
        assert!(!off.shapes_availability());
        assert_eq!(affect_availability(&off, derived, aging, 0, 56 * day, Some(1.0), true), derived);
        let stretch = AffectPolicy { arousal_stretch: 1.0, ..AffectPolicy::default() };
        let aroused = affect_availability(&stretch, derived, aging, 0, 56 * day, Some(1.0), false);
        assert!((aroused - 0.5).abs() < 1e-6, "{aroused}");
        assert_eq!(affect_availability(&stretch, 0.0, aging, 0, 56 * day, Some(1.0), false), 0.0);
        let floor = AffectPolicy { availability_floor: Some(0.6), ..AffectPolicy::default() };
        assert_eq!(affect_availability(&floor, derived, aging, 0, 56 * day, None, true), 0.6);
        assert_eq!(affect_availability(&floor, derived, aging, 0, 56 * day, Some(0.69), false), derived);
        assert_eq!(affect_availability(&floor, derived, aging, 0, 56 * day, Some(0.7), false), 0.6);
    }

    #[test]
    fn a_policy_number_out_of_range_is_refused_by_name_and_congruence_tilts_within_its_weight() {
        assert!(AffectPolicy::default().checked().is_ok());
        let refused = AffectPolicy { emotion_weight: 0.5, ..AffectPolicy::default() }.checked();
        assert_eq!(refused, Err(AffectPolicyRefused { name: "emotion_weight", value: 0.5 }));
        assert!(AffectPolicy { availability_floor: Some(f32::NAN), ..AffectPolicy::default() }.checked().is_err());
        let query = rating(0.5, 0.5, 0.5);
        assert_eq!(congruence_multiplier(Some(query), query, 0.4), Some(1.4));
        assert_eq!(congruence_multiplier(None, query, 0.4), None);
        assert_eq!(AffectPolicy::default().congruence_query(Some(query)), None);
    }

    #[test]
    fn a_rating_like_the_questions_scores_one() {
        let query = rating(0.5, 0.5, 0.5);
        let ratings = BTreeMap::from([(1_u32, query), (2, rating(-1.0, 0.0, 0.0))]);
        let scores = emotion_similarity_scores(query, &[1, 2, 3], &ratings);
        assert_eq!(scores[0], 1.0);
        assert!(scores[1] < scores[2] && scores[1] >= 0.0);
    }
}
