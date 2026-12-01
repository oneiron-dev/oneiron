// PORTED FROM crates/oneiron/src/rerank/affect.rs @ fc850abbb26
// lines 1 to 142, with the range check of a rating of crates/oneiron-contracts/src/affect/vad.rs (lines 20 to 95).
//! The two affect scorers over the ratings the caller may read (read through `affect.read` by the body): a
//! row's arousal, damped under a floor, and a row's closeness to the question's own rating. A row with no
//! rating is neutral, never invented. They score; they never hold a reply back.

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
        .map(|row| {
            let rating = ratings.get(row).copied().unwrap_or(Rating::NEUTRAL);
            let valence = (rating.valence - query.valence) / 2.0;
            let arousal = rating.arousal - query.arousal;
            let dominance = rating.dominance - query.dominance;
            (1.0 - (valence * valence + arousal * arousal + dominance * dominance) / 3.0).clamp(0.0, 1.0)
        })
        .collect()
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
    fn a_rating_like_the_questions_scores_one() {
        let query = rating(0.5, 0.5, 0.5);
        let ratings = BTreeMap::from([(1_u32, query), (2, rating(-1.0, 0.0, 0.0))]);
        let scores = emotion_similarity_scores(query, &[1, 2, 3], &ratings);
        assert_eq!(scores[0], 1.0);
        assert!(scores[1] < scores[2] && scores[1] >= 0.0);
    }
}
