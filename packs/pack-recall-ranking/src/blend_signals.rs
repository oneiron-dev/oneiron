// PORTED FROM crates/oneiron/src/pipeline/blend.rs @ fc850abbb26
// lines 143 to 157 (recency), 310 to 348 (the ghosts, the allowed rows) and 350 to 416 (contiguity), with the
// long-interval threshold of crates/oneiron-store/src/long_interval.rs (line 5).
//! The blend's signals that take values only: a row's recency, the vector hits no word read found (ghosts,
//! which the graph's gravity dampens), and the lift of rows whose time lies near the other hits'. The blend
//! itself (the fusion of the lists, the decay applied once) is Memory's kernel and the spine's.

use std::collections::HashSet;
use std::hash::Hash;

/// The widest sigma contiguity reads: fourteen days.
pub const LONG_INTERVAL_THRESHOLD_SECS: u64 = 14 * 86_400;
/// How much a row whose time touches every other hit's is lifted: by a fifth.
pub const CONTIGUITY_LIFT: f32 = 0.2;

const SECONDS_PER_DAY: f64 = 86_400.0;

/// A row's recency, `2^(-age / half_life)`. The age counts the ranking's own second, so a row written in
/// that second is one second old, not zero: at zero every half-life reads exactly 1 and rows of kinds with
/// different half-lives would tie for that one second.
pub fn recency(now_secs: u64, learned_at: u64, half_life_days: f64) -> f64 {
    let age_secs = now_secs.saturating_sub(learned_at).saturating_add(1) as f64;
    2.0_f64.powf(-age_secs / (half_life_days * SECONDS_PER_DAY))
}

/// The vector hits above `threshold` that no word read found: cosine ghosts. Both lists must be present.
pub fn cosine_ghosts<I: Eq + Hash + Clone>(
    vector_hits: Option<&[(I, f32)]>,
    word_hits: Option<&[I]>,
    threshold: f32,
) -> HashSet<I> {
    let (Some(vector_hits), Some(word_hits)) = (vector_hits, word_hits) else {
        return HashSet::new();
    };
    let words: HashSet<&I> = word_hits.iter().collect();
    vector_hits
        .iter()
        .filter(|(row, score)| *score > threshold && !words.contains(row))
        .map(|(row, _)| row.clone())
        .collect()
}

/// Lifts each score by how many of the other hits lie within a sigma of its time, by up to
/// `CONTIGUITY_LIFT`. `times` gives each score's range on the clock the read judged (a moment for the
/// learned clock), `None` for a row whose clocks are unknown, which is skipped and counts for no one. The
/// sigma is the read's, a zero sigma a day, never above `LONG_INTERVAL_THRESHOLD_SECS`. Sorted ends and
/// starts make it `n log n`.
pub fn lift_contiguous(scores: &mut [f32], times: &[Option<(u64, u64)>], sigma_secs: u64) {
    if scores.len() <= 1 || scores.len() != times.len() {
        return;
    }
    let sigma = crate::time_score::resolve_sigma_secs(sigma_secs).min(LONG_INTERVAL_THRESHOLD_SECS);
    let mut starts: Vec<u64> = times.iter().flatten().map(|&(start, _)| start).collect();
    let mut ends: Vec<u64> = times.iter().flatten().map(|&(_, end)| end).collect();
    starts.sort_unstable();
    ends.sort_unstable();
    let present = starts.len();
    let denominator = (scores.len() - 1) as f32;
    for (score, time) in scores.iter_mut().zip(times) {
        let Some((start, end)) = *time else {
            continue;
        };
        // Too far left: ending at or before `start - sigma`; none when `start < sigma`.
        let too_left = start
            .checked_sub(sigma)
            .map_or(0, |bound| ends.partition_point(|&other_end| other_end <= bound));
        // Too far right: starting at or after `end + sigma`; none when that overflows.
        let too_right = end
            .checked_add(sigma)
            .map_or(0, |bound| present - starts.partition_point(|&other_start| other_start < bound));
        let neighbours = (present - 1).saturating_sub(too_left + too_right);
        *score *= 1.0 + CONTIGUITY_LIFT * (neighbours as f32 / denominator.max(1.0));
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const DAY: u64 = 86_400;

    #[test]
    fn a_row_of_this_second_is_one_second_old() {
        let short = recency(1_000, 1_000, 7.0);
        let long = recency(1_000, 1_000, 365.0);
        assert!(short < 1.0 && long < 1.0 && short < long);
        assert!((recency(10 * DAY, 3 * DAY + 1, 7.0) - 0.5).abs() < 1e-9);
        assert_eq!(recency(0, 5, 28.0), recency(0, 0, 28.0));
    }

    #[test]
    fn a_ghost_is_a_strong_vector_hit_no_word_read_found() {
        let vector = [(1_u32, 0.9), (2, 0.9), (3, 0.1)];
        let ghosts = cosine_ghosts(Some(&vector[..]), Some(&[2_u32][..]), 0.3);
        assert_eq!(ghosts, HashSet::from([1]));
        assert!(cosine_ghosts(Some(&vector[..]), None, 0.3).is_empty());
    }

    #[test]
    fn rows_near_each_other_in_time_are_lifted_and_a_far_one_is_not() {
        let mut scores = [1.0_f32, 1.0, 1.0, 1.0];
        let times = [Some((10 * DAY, 10 * DAY)), Some((10 * DAY + 5, 10 * DAY + 5)), Some((400 * DAY, 400 * DAY)), None];
        lift_contiguous(&mut scores, &times, DAY);
        assert!((scores[0] - (1.0 + 0.2 / 3.0)).abs() < 1e-6);
        assert_eq!(scores[0], scores[1]);
        assert_eq!(scores[2], 1.0);
        assert_eq!(scores[3], 1.0);
    }

    proptest! {
        #[test]
        fn the_sorted_count_equals_the_count_over_every_pair(
            times in prop::collection::vec(prop::option::of((0_u64..40, 0_u64..10)), 2..30),
            sigma in 0_u64..30,
        ) {
            let times: Vec<Option<(u64, u64)>> = times.into_iter().map(|time| time.map(|(start, width)| (start * 3_600, (start + width) * 3_600))).collect();
            let mut fast = vec![1.0_f32; times.len()];
            lift_contiguous(&mut fast, &times, sigma * 3_600);
            let sigma = crate::time_score::resolve_sigma_secs(sigma * 3_600).min(LONG_INTERVAL_THRESHOLD_SECS);
            let denominator = (times.len() - 1) as f32;
            for (index, time) in times.iter().enumerate() {
                let expected = time.map_or(1.0, |(start, end)| {
                    let neighbours = times
                        .iter()
                        .enumerate()
                        .filter(|&(other, _)| other != index)
                        .filter_map(|(_, other)| *other)
                        .filter(|&(_, other_end)| other_end > start.saturating_sub(sigma) || start < sigma)
                        .filter(|&(other_start, _)| other_start < end + sigma)
                        .count();
                    1.0 + CONTIGUITY_LIFT * (neighbours as f32 / denominator)
                });
                prop_assert!((fast[index] - expected).abs() < 1e-6, "row {} {} {}", index, fast[index], expected);
            }
        }
    }
}
