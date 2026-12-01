// PORTED FROM crates/oneiron/src/pipeline/channels.rs @ fc850abbb26
// lines 28 to 59 and 512 to 605 (the time read's score and order) and 972 to 1001 (each read's fetch size),
// with the pure helpers of crates/oneiron/src/pipeline/support.rs (lines 113 to 214).
//! The score of a row in a read by time: how near its two clocks (when it happened, when it was learned)
//! lie to the question's window, blended with how recent it is; the order of those scores; and how many
//! rows each index read fetches. Every moment is an argument in seconds; nothing reads a clock.

use std::cmp::Ordering;

/// The width of a window given as one moment, and the sigma a zero sigma stands for: one day.
pub const DEFAULT_SIGMA_SECS: u64 = 86_400;
/// The smallest radius of a window by time: seven days.
pub const MIN_WINDOW_RADIUS_SECS: u64 = 7 * 86_400;
/// The default floor of a proximity score.
pub const TEMPORAL_FLOOR: f64 = 0.05;
/// The default decay constant of recency, `exp(-age / tau)`: the 28-day half-life of the old table, used as
/// it was (as tau, not as a half-life).
pub const RECENCY_DECAY_TAU_SECS: f64 = 28.0 * 86_400.0;
/// The default weight of proximity for an anchor of now, and how far it grows as the anchor ages.
pub const ALPHA_BASE: f64 = 0.7;
pub const ALPHA_RANGE: f64 = 0.3;
pub const ALPHA_TAU_SECS: f64 = 90.0 * 86_400.0;
/// The default depth each ranked list is fused at (the Setting `recall.fusion.list_depth`).
pub const FUSION_LIST_DEPTH: usize = 80;
/// The most rows one read fetches for a caller, unless the run's own depth is deeper.
pub const MAX_SEARCH_LIMIT: usize = 1_000;

/// Which clock of a row the window judges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnchorClock {
    Occurred,
    Learned,
    /// Both must lie near.
    Both,
    /// Either may lie near (a normalized noisy-or).
    #[default]
    Either,
}

/// A row's two clocks, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowClocks {
    pub occurred_start: u64,
    pub occurred_end: u64,
    pub learned_at: u64,
}

/// What a time read's scores share for one question.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeScoring {
    pub clock: AnchorClock,
    /// The window on the occurred clock.
    pub anchor: (u64, u64),
    /// The window on the learned clock: `anchor` unless the clock is `Both`.
    pub learned_anchor: (u64, u64),
    pub sigma: u64,
    pub now: u64,
    pub temporal_floor: f64,
    pub recency_decay_tau_secs: f64,
    /// The weight of proximity; recency takes the rest.
    pub alpha: f64,
}

/// A time read on both clocks named no window on the learned clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LearnedWindowMissing;

/// The window on the learned clock: the one given, which a read on both clocks cannot go without; the
/// occurred window for any other clock.
pub fn learned_window(
    clock: AnchorClock,
    anchor: (u64, u64),
    learned: (Option<u64>, Option<u64>),
) -> Result<(u64, u64), LearnedWindowMissing> {
    match (clock, learned) {
        (AnchorClock::Both, (Some(start), Some(end))) => Ok((start, end)),
        (AnchorClock::Both, _) => Err(LearnedWindowMissing),
        _ => Ok(anchor),
    }
}

/// The sigma of the next round of a widening window: twice this one, never zero.
pub fn next_round_sigma(sigma: u64) -> u64 {
    sigma.saturating_mul(2).max(1)
}

/// The weight of proximity, and of recency, for an anchor that ends at `anchor_end`: the older the anchor,
/// the more proximity weighs.
pub fn proximity_weights(now: u64, anchor_end: u64, alpha_base: f64, alpha_range: f64, alpha_tau_secs: f64) -> (f64, f64) {
    let anchor_age = now.abs_diff(anchor_end) as f64;
    let alpha = alpha_base + alpha_range * (1.0 - (-anchor_age / alpha_tau_secs).exp());
    (alpha, 1.0 - alpha)
}

/// One row's score in a read by time, with the tie-break among rows whose clocks lie inside the window:
/// the distance of their middle from the window's middle (`u64::MAX` for a row outside it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeScore<I> {
    pub row: I,
    pub score: f32,
    pub overlap_tiebreak: u64,
}

/// Scores one row against the question's window.
pub fn score_by_time<I>(row: I, clocks: RowClocks, scoring: &TimeScoring) -> TimeScore<I> {
    let (anchor_start, anchor_end) = scoring.anchor;
    let d_occurred = interval_distance(clocks.occurred_start, clocks.occurred_end, anchor_start, anchor_end);
    let d_learned = point_interval_distance(clocks.learned_at, scoring.learned_anchor.0, scoring.learned_anchor.1);
    let occurred = sigmoid(d_occurred, scoring.sigma, scoring.temporal_floor);
    let learned = sigmoid(d_learned, scoring.sigma, scoring.temporal_floor);
    let proximity = combine_proximity(scoring.clock, occurred, learned, scoring.temporal_floor);
    let age = scoring.now.saturating_sub(clocks.learned_at) as f64;
    let recency = (-age / scoring.recency_decay_tau_secs).exp();
    let score = (scoring.alpha * proximity + (1.0 - scoring.alpha) * recency) as f32;
    let anchor_mid = midpoint(anchor_start, anchor_end);
    let learned_mid = midpoint(scoring.learned_anchor.0, scoring.learned_anchor.1);
    let occurred_mid = midpoint(clocks.occurred_start, clocks.occurred_end);
    let overlap_tiebreak = match scoring.clock {
        AnchorClock::Learned if d_learned == 0 => clocks.learned_at.abs_diff(learned_mid),
        AnchorClock::Both if d_occurred == 0 && d_learned == 0 => occurred_mid
            .abs_diff(anchor_mid)
            .saturating_add(clocks.learned_at.abs_diff(learned_mid)),
        AnchorClock::Occurred | AnchorClock::Either if d_occurred == 0 => occurred_mid.abs_diff(anchor_mid),
        _ => u64::MAX,
    };
    TimeScore {
        row,
        score,
        overlap_tiebreak,
    }
}

/// Best first: the higher score, then the nearer middle, then the row's own order (its key).
pub fn compare_time_scores<I: Ord>(a: &TimeScore<I>, b: &TimeScore<I>) -> Ordering {
    b.score
        .total_cmp(&a.score)
        .then_with(|| a.overlap_tiebreak.cmp(&b.overlap_tiebreak))
        .then_with(|| a.row.cmp(&b.row))
}

pub fn sort_time_scores<I: Ord>(scores: &mut [TimeScore<I>]) {
    scores.sort_unstable_by(compare_time_scores);
}

/// Keeps the `keep` best of `scores`, unordered: the set a sort and a truncation keep, in linear time.
pub fn retain_best_time_scores<I: Ord>(scores: &mut Vec<TimeScore<I>>, keep: usize) {
    if scores.len() > keep {
        scores.select_nth_unstable_by(keep, compare_time_scores);
        scores.truncate(keep);
    }
}

/// The two ends of a range, in order.
pub fn normalize_range(start: u64, end: u64) -> (u64, u64) {
    if start <= end { (start, end) } else { (end, start) }
}

/// The middle of a range, with no overflow.
pub fn midpoint(start: u64, end: u64) -> u64 {
    let (start, end) = normalize_range(start, end);
    start / 2 + end / 2 + (start % 2 + end % 2) / 2
}

/// A range's width; a range of one moment counts as one day.
pub fn effective_range_width(start: u64, end: u64) -> u64 {
    match end.saturating_sub(start) {
        0 => DEFAULT_SIGMA_SECS,
        width => width,
    }
}

/// The radius of the first window: twice the range, three sigmas, or seven days, whichever is widest.
pub fn window_radius(range_width: u64, sigma_secs: u64) -> u64 {
    range_width
        .saturating_mul(2)
        .max(resolve_sigma_secs(sigma_secs).saturating_mul(3))
        .max(MIN_WINDOW_RADIUS_SECS)
}

/// The gap between two ranges; zero when they meet.
pub fn interval_distance(a_start: u64, a_end: u64, b_start: u64, b_end: u64) -> u64 {
    let (a_start, a_end) = normalize_range(a_start, a_end);
    let (b_start, b_end) = normalize_range(b_start, b_end);
    if a_start.max(b_start) <= a_end.min(b_end) {
        0
    } else if a_end < b_start {
        b_start - a_end
    } else {
        a_start - b_end
    }
}

/// The gap between a moment and a range; zero inside it.
pub fn point_interval_distance(point: u64, start: u64, end: u64) -> u64 {
    let (start, end) = normalize_range(start, end);
    point.saturating_sub(end).max(start.saturating_sub(point))
}

pub fn intervals_overlap(a_start: u64, a_end: u64, b_start: u64, b_end: u64) -> bool {
    interval_distance(a_start, a_end, b_start, b_end) == 0
}

/// A proximity from `floor` (far) to 1 (near) that falls past one sigma, over a quarter sigma's steepness.
pub fn sigmoid(distance_secs: u64, sigma_secs: u64, floor: f64) -> f64 {
    let sigma = resolve_sigma_secs(sigma_secs) as f64;
    let steepness = sigma / 4.0;
    (1.0 - floor) / (1.0 + ((distance_secs as f64 - sigma) / steepness).exp()) + floor
}

/// A sigma of zero stands for one day.
pub fn resolve_sigma_secs(sigma_secs: u64) -> u64 {
    if sigma_secs == 0 { DEFAULT_SIGMA_SECS } else { sigma_secs }
}

/// The two clocks' proximities as one: the floor is taken off each before they combine and added back
/// once, so `Both` is their product and `Either` their normalized noisy-or.
pub fn combine_proximity(clock: AnchorClock, occurred: f64, learned: f64, floor: f64) -> f64 {
    let span = 1.0 - floor;
    let net = |value: f64| ((value - floor) / span).clamp(0.0, 1.0);
    match clock {
        AnchorClock::Occurred => occurred,
        AnchorClock::Learned => learned,
        AnchorClock::Both => net(occurred) * net(learned) * span + floor,
        AnchorClock::Either => (1.0 - (1.0 - net(occurred)) * (1.0 - net(learned))) * span + floor,
    }
}

/// How many rows a ranked read fetches for a caller that asked for `requested`: at least the fusion's list
/// depth, so the fusion's scale does not move with the reply's size. Zero stays zero.
pub fn fusion_fetch_limit(requested: usize, list_depth: usize) -> usize {
    if requested == 0 { 0 } else { requested.max(list_depth) }
}

/// How many rows a word read narrowed by a scope fetches: never past the window, `MAX_SEARCH_LIMIT` or the
/// run's own deeper `depth`.
pub fn scoped_word_read_limit(requested: usize, depth: usize) -> usize {
    requested.min(MAX_SEARCH_LIMIT.max(depth))
}

/// How many rows a vector walk fetches: a walk its scope narrows from inside fetches the whole window; any
/// other the request, never past the window. Zero stays zero.
pub fn scoped_vector_read_limit(requested: usize, narrowed: bool, depth: usize) -> usize {
    let window = MAX_SEARCH_LIMIT.max(depth);
    match (requested, narrowed) {
        (0, _) => 0,
        (_, true) => window,
        (requested, false) => requested.min(window),
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const DAY: u64 = 86_400;

    fn scoring(clock: AnchorClock, anchor: (u64, u64), now: u64) -> TimeScoring {
        let (alpha, _) = proximity_weights(now, anchor.1, ALPHA_BASE, ALPHA_RANGE, ALPHA_TAU_SECS);
        TimeScoring {
            clock,
            anchor,
            learned_anchor: anchor,
            sigma: DAY,
            now,
            temporal_floor: TEMPORAL_FLOOR,
            recency_decay_tau_secs: RECENCY_DECAY_TAU_SECS,
            alpha,
        }
    }

    #[test]
    fn a_row_inside_the_window_outranks_one_far_from_it_and_nearer_middles_break_ties() {
        let now = 1_000 * DAY;
        let window = (100 * DAY, 110 * DAY);
        let s = scoring(AnchorClock::Occurred, window, now);
        let clocks = |start, end| RowClocks { occurred_start: start, occurred_end: end, learned_at: 500 * DAY };
        let mut scores = vec![
            score_by_time(3_u32, clocks(300 * DAY, 300 * DAY), &s),
            score_by_time(2, clocks(101 * DAY, 101 * DAY), &s),
            score_by_time(1, clocks(105 * DAY, 105 * DAY), &s),
        ];
        sort_time_scores(&mut scores);
        assert_eq!(scores.iter().map(|score| score.row).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert_eq!(scores[2].overlap_tiebreak, u64::MAX);
        assert_eq!(scores[0].score, scores[1].score);
    }

    #[test]
    fn both_clocks_must_lie_near_and_either_may() {
        let floor = TEMPORAL_FLOOR;
        assert!((combine_proximity(AnchorClock::Both, 1.0, floor, floor) - floor).abs() < 1e-12);
        assert!((combine_proximity(AnchorClock::Either, 1.0, floor, floor) - 1.0).abs() < 1e-12);
        assert_eq!(combine_proximity(AnchorClock::Occurred, 0.3, 0.9, floor), 0.3);
    }

    #[test]
    fn a_read_on_both_clocks_refuses_to_go_without_a_learned_window() {
        assert_eq!(learned_window(AnchorClock::Both, (1, 2), (Some(5), None)), Err(LearnedWindowMissing));
        assert_eq!(learned_window(AnchorClock::Both, (1, 2), (Some(5), Some(9))), Ok((5, 9)));
        assert_eq!(learned_window(AnchorClock::Either, (1, 2), (None, None)), Ok((1, 2)));
        assert_eq!(next_round_sigma(0), 1);
        assert_eq!(next_round_sigma(u64::MAX), u64::MAX);
    }

    #[test]
    fn an_older_anchor_weighs_proximity_more() {
        let (near, _) = proximity_weights(100 * DAY, 100 * DAY, ALPHA_BASE, ALPHA_RANGE, ALPHA_TAU_SECS);
        let (old, rest) = proximity_weights(1_000 * DAY, 100 * DAY, ALPHA_BASE, ALPHA_RANGE, ALPHA_TAU_SECS);
        assert_eq!(near, ALPHA_BASE);
        assert!(old > near && old <= ALPHA_BASE + ALPHA_RANGE);
        assert!((old + rest - 1.0).abs() < 1e-12);
    }

    #[test]
    fn fetch_sizes_keep_zero_and_the_window() {
        assert_eq!(fusion_fetch_limit(0, FUSION_LIST_DEPTH), 0);
        assert_eq!(fusion_fetch_limit(5, FUSION_LIST_DEPTH), 80);
        assert_eq!(fusion_fetch_limit(200, FUSION_LIST_DEPTH), 200);
        assert_eq!(scoped_word_read_limit(5_000, 0), MAX_SEARCH_LIMIT);
        assert_eq!(scoped_word_read_limit(5_000, 2_000), 2_000);
        assert_eq!(scoped_vector_read_limit(0, true, 0), 0);
        assert_eq!(scoped_vector_read_limit(3, true, 0), MAX_SEARCH_LIMIT);
        assert_eq!(scoped_vector_read_limit(3, false, 0), 3);
        assert_eq!(window_radius(0, 0), MIN_WINDOW_RADIUS_SECS);
        assert_eq!(window_radius(10 * DAY, 0), 20 * DAY);
        assert_eq!(effective_range_width(5, 5), DEFAULT_SIGMA_SECS);
    }

    proptest! {
        #[test]
        fn distances_and_middles_take_any_moments_without_overflow(a in any::<u64>(), b in any::<u64>(), c in any::<u64>(), d in any::<u64>()) {
            let (low, high) = normalize_range(a, b);
            let middle = midpoint(a, b);
            prop_assert!(low <= middle && middle <= high);
            prop_assert_eq!(interval_distance(a, b, c, d), interval_distance(c, d, a, b));
            prop_assert_eq!(point_interval_distance(c, a, b), interval_distance(c, c, a, b));
            prop_assert_eq!(intervals_overlap(a, b, c, d), interval_distance(a, b, c, d) == 0);
        }

        #[test]
        fn keeping_the_best_keeps_what_a_sort_and_a_cut_keep(scores in prop::collection::vec((0_u32..50, 0_u8..4, 0_u64..4), 0..40), keep in 0_usize..45) {
            let mut seen = std::collections::BTreeSet::new();
            let scores: Vec<TimeScore<u32>> = scores
                .into_iter()
                .filter(|(row, ..)| seen.insert(*row))
                .map(|(row, score, overlap_tiebreak)| TimeScore { row, score: f32::from(score), overlap_tiebreak })
                .collect();
            let mut sorted = scores.clone();
            sort_time_scores(&mut sorted);
            sorted.truncate(keep);
            let mut best = scores;
            retain_best_time_scores(&mut best, keep);
            sort_time_scores(&mut best);
            prop_assert_eq!(best, sorted);
        }
    }
}
