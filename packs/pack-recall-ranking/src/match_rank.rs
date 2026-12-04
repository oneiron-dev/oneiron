// PORTED FROM crates/oneiron/src/pipeline/execution/channels/entity_rank.rs @ fc850abbb26
// lines 1 to 154.
//! Rows the question did not match rank below the rows it did. The question matched a row that a word,
//! vector, sound, second-question or media read scored, or that the read by time scored on a window the
//! question or the caller named; graph mass, recency and the effort's anchor of now are no match. The
//! budget's room for matched rows (see `budget_cut`) reads this one test.

/// Which read gave a row a part of its score.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScorePart {
    Words,
    Vector,
    Sound,
    SecondQuestion,
    SecondQuestionRetry,
    Media,
    Time,
    Graph,
    Other,
}

/// Whether the question matched a row itself: a part above zero from a matching read.
pub fn matched_by_question(parts: &[(ScorePart, f32)], time_is_question: bool) -> bool {
    parts.iter().any(|&(part, score)| {
        score > 0.0
            && match part {
                ScorePart::Words
                | ScorePart::Vector
                | ScorePart::Sound
                | ScorePart::SecondQuestion
                | ScorePart::SecondQuestionRetry
                | ScorePart::Media => true,
                ScorePart::Time => time_is_question,
                ScorePart::Graph | ScorePart::Other => false,
            }
    })
}

/// One ranked row as the rule sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchRow<I> {
    pub row: I,
    pub score: f32,
    /// The question matched it (`matched_by_question`).
    pub matched: bool,
    /// A person, an organisation or a relationship: the rows a graph walk pools a writer's mass into.
    pub named_entity: bool,
}

/// Moves each row the question did not match to just after the last row it did, keeping their order, and
/// caps their scores below the weakest match, each a step under the one before, so a later sort keeps them
/// there (scores stay at or above zero's step, where a match may score zero).
///
/// A named entity moves in every run: a graph walk pools every seed's mass into a message's writer, and a
/// person's slower decay keeps it fresh. Any other row moves only while the order is the blend's
/// (`every_kind`; old FIX 22182: ten fresh rows the graph and the anchor of now found outranked the two
/// claims the question's one word matched, and the limit cut those claims). A reranked order stands. With no
/// match at all (a question only of the graph or of time) nothing moves.
pub fn rank_unmatched_below_matches<I: Copy>(rows: &mut Vec<MatchRow<I>>, every_kind: bool) {
    let Some(last_match) = rows.iter().rposition(|row| row.matched) else {
        return;
    };
    // Every match sits at or before `last_match`, so the floor is whole before the rows after it are read.
    // A row after it can still outscore the floor when a rerank set the order, so it is capped too.
    let mut floor = f32::INFINITY;
    let mut demote = vec![false; rows.len()];
    for (index, row) in rows.iter().enumerate() {
        if row.matched {
            floor = floor.min(row.score);
        } else if index < last_match || row.score >= floor {
            demote[index] = every_kind || row.named_entity;
        }
    }
    if !demote.contains(&true) {
        return;
    }
    let mut moved = Vec::new();
    let mut index = 0;
    rows.retain(|row| {
        let keep = index >= last_match || !demote[index];
        if !keep {
            moved.push(*row);
        }
        index += 1;
        keep
    });
    let mut cap = floor;
    let mut below = |score: f32| {
        if cap > 0.0 {
            cap = cap.next_down();
        }
        cap = cap.min(score);
        cap
    };
    for row in &mut moved {
        row.score = below(row.score);
    }
    // Rows after `last_match` keep their indices: as many leave before it as come back right after it.
    let at = last_match + 1 - moved.len();
    rows.splice(at..at, moved);
    for (row, _) in rows.iter_mut().zip(&demote).skip(last_match + 1).filter(|(_, demoted)| **demoted) {
        row.score = below(row.score);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(row: u32, score: f32, matched: bool, named_entity: bool) -> MatchRow<u32> {
        MatchRow { row, score, matched, named_entity }
    }

    #[test]
    fn graph_mass_recency_and_the_anchor_of_now_are_no_match() {
        assert!(matched_by_question(&[(ScorePart::Graph, 0.9), (ScorePart::Words, 0.1)], false));
        assert!(!matched_by_question(&[(ScorePart::Graph, 0.9), (ScorePart::Time, 0.8)], false));
        assert!(matched_by_question(&[(ScorePart::Time, 0.8)], true));
        assert!(!matched_by_question(&[(ScorePart::Vector, 0.0)], false));
    }

    #[test]
    fn fix_22182_fresh_rows_the_question_never_named_move_below_its_matches() {
        let mut rows = vec![row(1, 0.9, false, false), row(2, 0.8, false, false), row(3, 0.5, true, false), row(4, 0.4, true, false), row(5, 0.3, false, false)];
        rank_unmatched_below_matches(&mut rows, true);
        assert_eq!(rows.iter().map(|row| row.row).collect::<Vec<_>>(), vec![3, 4, 1, 2, 5]);
        assert!(rows[2].score < 0.4 && rows[3].score < rows[2].score && rows[4].score <= rows[3].score);
    }

    #[test]
    fn after_a_rerank_only_a_named_entity_moves_and_with_no_match_nothing_does() {
        let mut rows = vec![row(1, 0.9, false, true), row(2, 0.8, false, false), row(3, 0.5, true, false)];
        rank_unmatched_below_matches(&mut rows, false);
        assert_eq!(rows.iter().map(|row| row.row).collect::<Vec<_>>(), vec![2, 3, 1]);
        let mut unmatched = vec![row(1, 0.9, false, true), row(2, 0.8, false, false)];
        let before = unmatched.clone();
        rank_unmatched_below_matches(&mut unmatched, true);
        assert_eq!(unmatched, before);
    }

    #[test]
    fn a_match_scoring_zero_keeps_the_moved_rows_at_zero() {
        let mut rows = vec![row(1, 0.9, false, false), row(2, 0.0, true, false)];
        rank_unmatched_below_matches(&mut rows, true);
        assert_eq!(rows.iter().map(|row| (row.row, row.score)).collect::<Vec<_>>(), vec![(2, 0.0), (1, 0.0)]);
    }
}
