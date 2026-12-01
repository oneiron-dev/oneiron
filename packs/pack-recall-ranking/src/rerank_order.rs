// PORTED FROM crates/oneiron/src/memory/recall/paid.rs @ fc850abbb26
// lines 54 to 57 and 770 to 799 (the rows a short rerank left unscored, the model name repeated), with
// crates/oneiron/src/pipeline/execution/channels/rerank.rs lines 515 to 578 (rows set aside, the cap below the block).
//! The order around a model's rerank: rows the reranker did not score sort below every row it did, so a
//! later sort keeps the block's boundary. The call itself is the nested verb `model.rerank`, the spine's.

/// The most bytes of a model name the reply repeats.
pub const SERVED_MODEL_MAX_LEN: usize = 200;

/// Scores for the rows a rerank that stopped short left unscored (old FIX 11772), after the prefix it scored:
/// each a step below every score it gave and above the empty rows, in the order they came, so the block keeps
/// that order for them; a row sent empty scores last, as a scored one does.
pub fn rank_unscored_below(scores: &mut Vec<f32>, sent_empty: &[bool]) {
    let mut next = scores
        .iter()
        .copied()
        .filter(|score| score.is_finite() && *score > f32::MIN)
        .reduce(f32::min)
        .unwrap_or(0.0);
    for &empty in sent_empty.iter().skip(scores.len()) {
        if empty {
            scores.push(f32::MIN);
        } else {
            next = next.next_down();
            scores.push(next);
        }
    }
}

/// Whether the name a provider gave for the model that answered is one the reply repeats: printable ASCII with
/// no space, 1 to `SERVED_MODEL_MAX_LEN` bytes. Anything else is dropped, as though it named none.
pub fn reported_model(name: &str) -> bool {
    (1..=SERVED_MODEL_MAX_LEN).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_graphic())
}

/// Moves the block's rows that do not hold their words after the rows that are reranked, each group in its
/// first order; answers how many were set aside. Their words bind nothing.
pub fn set_aside_unscored<T: Copy>(block: &mut [T], unscored: &[bool]) -> usize {
    if block.len() != unscored.len() || !unscored.contains(&true) {
        return 0;
    }
    let kept = block.iter().zip(unscored).filter(|(_, aside)| !**aside).map(|(row, _)| *row);
    let aside: Vec<T> = block.iter().zip(unscored).filter(|(_, aside)| **aside).map(|(row, _)| *row).collect();
    let ordered: Vec<T> = kept.chain(aside.iter().copied()).collect();
    block.copy_from_slice(&ordered);
    aside.len()
}

/// Caps every row the reranker did not score below every row it did: the rows set aside step down from the
/// weakest reranked score, in their order; a row past the block keeps its score unless it reaches that weakest
/// score, and then steps down too. At a weakest score of zero no step is taken (no score is below zero); those
/// rows tie there, after it.
pub fn cap_unscored(reranked: &[f32], set_aside: &mut [f32], past: &mut [f32]) {
    let floor = reranked.iter().copied().fold(f32::INFINITY, f32::min);
    let mut cap = floor;
    for score in set_aside {
        if cap > 0.0 {
            cap = cap.next_down();
        }
        cap = cap.min(*score);
        *score = cap;
    }
    for score in past {
        if *score >= floor {
            if cap > 0.0 {
                cap = cap.next_down();
            }
            *score = cap;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_11772_rows_a_short_rerank_left_unscored_follow_in_order_and_empty_rows_last() {
        let mut scores = vec![0.9, 0.4];
        rank_unscored_below(&mut scores, &[false, false, false, true, false]);
        assert_eq!(scores.len(), 5);
        assert!(scores[2] < 0.4 && scores[4] < scores[2]);
        assert_eq!(scores[3], f32::MIN);
        let mut none = Vec::new();
        rank_unscored_below(&mut none, &[false]);
        assert!(none[0] < 0.0);
    }

    #[test]
    fn a_model_name_is_repeated_only_when_printable_and_short() {
        assert!(reported_model("model-a-2026"));
        assert!(!reported_model(""));
        assert!(!reported_model("model a"));
        assert!(!reported_model(&"m".repeat(201)));
    }

    #[test]
    fn rows_set_aside_and_rows_past_the_block_sort_below_the_reranked() {
        let mut block = [1_u32, 2, 3, 4];
        assert_eq!(set_aside_unscored(&mut block, &[false, true, false, true]), 2);
        assert_eq!(block, [1, 3, 2, 4]);
        let mut aside = [0.95_f32, 0.1];
        let mut past = [0.6_f32, 0.2];
        cap_unscored(&[0.8, 0.5], &mut aside, &mut past);
        assert!(aside[0] < 0.5 && aside[1] == 0.1);
        assert!(past[0] < aside[1] && past[1] == 0.2);
        let mut at_zero = [0.3_f32];
        cap_unscored(&[0.0], &mut at_zero, &mut []);
        assert_eq!(at_zero, [0.0]);
    }
}
