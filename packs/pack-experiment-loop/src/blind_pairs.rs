// PORTED FROM crates/oneiron/src/skill_optimize/decisions/replay_pairs.rs @ fc850abbb26
//! The pairs of a blind preference (FIX 1091): each reserved response is scored on its own task by the common
//! rubric, and the responses whose scores are closest pair, same-task pairs first, then the rest across tasks. The
//! scores come in as values (a response that abstained has none and pairs with none); the preference question that
//! reads each pair is the spine's (`checkin.decide`).

use std::collections::BTreeMap;

/// Pairs one blind preference takes, at most (old `decisions.rs::MAX_BLIND_PAIRS`).
pub const MAX_BLIND_PAIRS: usize = 32;

/// One reserved receipt's response as the pairing reads it: its receipt and the task it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayResponse<'a> {
    pub receipt: &'a str,
    pub task: &'a str,
}

/// Why a pairing is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlindPairRefusal {
    /// More pairs asked for than [`MAX_BLIND_PAIRS`].
    OverCeiling,
    /// The scores do not match the responses one for one.
    ScoresNotOfResponses,
}

/// At most `most` pairs (indexes into `responses`, the lesser first), the closest neighbours in score order within
/// any one task first, then across tasks. A tie in the gap goes to the pair with the lesser receipts; no gap is too
/// wide to pair.
pub fn closest_pairs(
    responses: &[ReplayResponse<'_>],
    scores: &[Option<f32>],
    most: usize,
) -> Result<Vec<[usize; 2]>, BlindPairRefusal> {
    if most > MAX_BLIND_PAIRS {
        return Err(BlindPairRefusal::OverCeiling);
    }
    if scores.len() != responses.len() {
        return Err(BlindPairRefusal::ScoresNotOfResponses);
    }
    let mut scored: Vec<(usize, f32)> = scores
        .iter()
        .enumerate()
        .filter_map(|(at, score)| score.map(|score| (at, score)))
        .collect();
    scored.sort_by(|a, b| {
        a.1.total_cmp(&b.1)
            .then_with(|| responses[a.0].receipt.cmp(responses[b.0].receipt))
    });
    let mut tasks: BTreeMap<&str, Vec<(usize, f32)>> = BTreeMap::new();
    for &(at, score) in &scored {
        tasks
            .entry(responses[at].task)
            .or_default()
            .push((at, score));
    }
    let same_task: Vec<Vec<(usize, f32)>> = tasks.into_values().collect();
    let mut paired = vec![false; responses.len()];
    let mut pairs = Vec::new();
    take_closest(responses, &same_task, &mut paired, &mut pairs, most);
    take_closest(responses, &[scored], &mut paired, &mut pairs, most);
    Ok(pairs)
}

/// Until `pairs` holds `most`, takes the unpaired neighbours on any one of `lines` (each in score order) with the
/// least gap, ties to the lesser receipts; stops when no line has two left. Each round is linear in the responses and
/// there are at most [`MAX_BLIND_PAIRS`] rounds.
fn take_closest(
    responses: &[ReplayResponse<'_>],
    lines: &[Vec<(usize, f32)>],
    paired: &mut [bool],
    pairs: &mut Vec<[usize; 2]>,
    most: usize,
) {
    let receipts = |[first, second]: [usize; 2]| {
        let (first, second) = (responses[first].receipt, responses[second].receipt);
        (first.min(second), first.max(second))
    };
    while pairs.len() < most {
        let mut best: Option<(f32, [usize; 2])> = None;
        for line in lines {
            let mut open = line.iter().filter(|(at, _)| !paired[*at]);
            let Some(mut low) = open.next() else {
                continue;
            };
            for high in open {
                let gap = high.1 - low.1;
                let pair = [low.0.min(high.0), low.0.max(high.0)];
                let closer = best.is_none_or(|(least, held)| {
                    gap.total_cmp(&least)
                        .then_with(|| receipts(pair).cmp(&receipts(held)))
                        .is_lt()
                });
                if closer {
                    best = Some((gap, pair));
                }
                low = high;
            }
        }
        let Some((_, pair)) = best else {
            return;
        };
        paired[pair[0]] = true;
        paired[pair[1]] = true;
        pairs.push(pair);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response<'a>(receipt: &'a str, task: &'a str) -> ReplayResponse<'a> {
        ReplayResponse { receipt, task }
    }

    #[test]
    fn same_task_neighbours_pair_first_then_the_rest_across_tasks() {
        let responses = [
            response("r1", "a"),
            response("r2", "a"),
            response("r3", "b"),
            response("r4", "a"),
            response("r5", "b"),
        ];
        let scores = [Some(0.25), Some(0.5), Some(0.5625), Some(0.875), None];
        let pairs = closest_pairs(&responses, &scores, 4).unwrap();
        assert_eq!(
            pairs,
            [[0, 1], [2, 3]],
            "task a pairs first; an abstained response pairs with none"
        );
    }

    #[test]
    fn a_tie_in_the_gap_goes_to_the_lesser_receipts_and_most_is_kept() {
        let responses = [
            response("r3", "a"),
            response("r4", "a"),
            response("r1", "b"),
            response("r2", "b"),
        ];
        let scores = [Some(0.125), Some(0.25), Some(0.5), Some(0.625)];
        assert_eq!(closest_pairs(&responses, &scores, 1).unwrap(), [[2, 3]]);
        assert_eq!(
            closest_pairs(&responses, &scores, MAX_BLIND_PAIRS + 1),
            Err(BlindPairRefusal::OverCeiling)
        );
        assert_eq!(
            closest_pairs(&responses, &scores[..3], 1),
            Err(BlindPairRefusal::ScoresNotOfResponses)
        );
    }
}
