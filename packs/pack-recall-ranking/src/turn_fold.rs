// PORTED FROM crates/oneiron/src/pipeline/execution/channels/turn_fold.rs @ fc850abbb26
// lines 1 to 179 (the fold, the carried evidence, the count of distinct turns); `turn_of`, a read of an edge,
// is the spine's. With the kinds a search returns, crates/oneiron/src/memory/recall/selection.rs lines 1 to 70 and
// the container kinds of crates/oneiron/src/memory/recall/mod.rs lines 92 to 97.
//! A message hit folds into its turn, so one reply never holds both: the turn is the unit a reply returns,
//! and a word hit on one of its messages is a hit on it. A turn stands in for its message only when the run
//! would admit the turn itself; the spine resolves that and hands each row's fold in.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::match_rank::ScorePart;

/// What a row stands as once folded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folded<I> {
    /// Not a message, or a message whose turn the run refuses (unless only turns are kept).
    Itself,
    /// A message whose turn the run admits.
    Turn(I),
    /// A message whose turn the run refuses, when only turns are kept.
    Dropped,
}

/// Puts each message's turn in its place and keeps one row per turn, at the best place any of them held;
/// answers the messages each turn took in, best first, so its item can quote the words that matched. The
/// turn takes in each message's evidence too, the better score on a read both carry, so the no-match check
/// and the run row see the words that matched on the row that now holds them.
pub fn fold_messages_into_turns<I: Copy + Eq + Hash>(
    rows: &mut Vec<(I, f32)>,
    evidence: &mut HashMap<I, Vec<(ScorePart, f32)>>,
    mut fold_of: impl FnMut(&I) -> Folded<I>,
) -> HashMap<I, Vec<I>> {
    let mut cited: HashMap<I, Vec<I>> = HashMap::new();
    let mut placed = HashSet::new();
    let mut folded = Vec::with_capacity(rows.len());
    for (row, score) in rows.drain(..) {
        let into = match fold_of(&row) {
            Folded::Itself => row,
            Folded::Turn(turn) => turn,
            Folded::Dropped => continue,
        };
        if into != row {
            cited.entry(into).or_default().push(row);
            if let Some(message) = evidence.get(&row).cloned() {
                carry_evidence(evidence.entry(into).or_default(), &message);
            }
        }
        if placed.insert(into) {
            folded.push((into, score));
        }
    }
    *rows = folded;
    cited
}

/// Adds a message's evidence to its turn's, keeping the better score on a read both carry.
pub fn carry_evidence(turn: &mut Vec<(ScorePart, f32)>, message: &[(ScorePart, f32)]) {
    for &(part, score) in message {
        match turn.iter_mut().find(|(held, _)| *held == part) {
            Some(held) if score > held.1 => held.1 = score,
            Some(_) => {}
            None => turn.push((part, score)),
        }
    }
}

/// How many leading rows it takes to hold `bound` distinct results once folded, or `None` when all of them
/// hold fewer: the word read asks again, doubled, until it does. Each row counts as what the fold makes of
/// it, so a dropped message cannot fill the bound with a result the fold then drops.
pub fn rows_holding_distinct_results<I: Copy + Eq + Hash>(
    rows: &[I],
    bound: usize,
    mut fold_of: impl FnMut(&I) -> Folded<I>,
) -> Option<usize> {
    if bound == 0 {
        return Some(0);
    }
    let mut distinct = HashSet::new();
    for (index, row) in rows.iter().enumerate() {
        let result = match fold_of(row) {
            Folded::Itself => *row,
            Folded::Turn(turn) => turn,
            Folded::Dropped => continue,
        };
        if distinct.insert(result) && distinct.len() == bound {
            return Some(index + 1);
        }
    }
    None
}

/// The kinds a search returns when the caller names none: every kind but the containers.
// NAMES[memory]: the kind names are the old engine's until Memory's are published.
pub const CONTAINER_KINDS: [&str; 4] = ["conversation", "session", "facet", "world"];
// NAMES[talk]: a message is an entity of the kind `talk.message` whose field `turn` holds its turn's key bytes in
// lowercase hex; a turn is an entity of the kind `talk.turn` (as the published names of `tagging` read them; `talk`
// has published none).
/// The kind of a message.
pub const MESSAGE: &str = "talk.message";
/// The kind of a turn.
pub const TURN: &str = "talk.turn";

/// How a message hit is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldMode {
    /// As its turn when the run admits the turn, else as itself.
    Fold,
    /// As its turn, or not at all.
    TurnsOnly,
}

/// The kinds a search returns: `None` for every kind but `CONTAINER_KINDS`; a list, sorted and unique.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedKinds(Option<Vec<String>>);

impl AskedKinds {
    pub fn new(kinds: Option<Vec<String>>) -> Self {
        Self(kinds.map(|mut kinds| {
            kinds.sort_unstable();
            kinds.dedup();
            kinds
        }))
    }

    pub fn listed(&self) -> Option<&[String]> {
        self.0.as_deref()
    }

    /// A list that names turns but not messages still finds a turn by its messages' words: each message comes
    /// back as its turn or not at all.
    fn messages_only_as_turns(&self) -> bool {
        self.0.as_ref().is_some_and(|kinds| {
            kinds.binary_search_by(|kind| kind.as_str().cmp(TURN)).is_ok()
                && kinds.binary_search_by(|kind| kind.as_str().cmp(MESSAGE)).is_err()
        })
    }

    pub fn fold_mode(&self) -> FoldMode {
        if self.messages_only_as_turns() { FoldMode::TurnsOnly } else { FoldMode::Fold }
    }

    /// Whether a row of `kind` enters the run.
    pub fn admits(&self, kind: &str) -> bool {
        match &self.0 {
            Some(kinds) => {
                kinds.binary_search_by(|named| named.as_str().cmp(kind)).is_ok()
                    || (self.messages_only_as_turns() && kind == MESSAGE)
            }
            None => !CONTAINER_KINDS.contains(&kind),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_naming_turns_but_not_messages_takes_messages_only_as_turns() {
        let every = AskedKinds::new(None);
        assert!(every.admits("claim") && every.admits(MESSAGE) && !every.admits("session"));
        assert_eq!(every.fold_mode(), FoldMode::Fold);
        let turns = AskedKinds::new(Some(vec![TURN.into(), "claim".into(), TURN.into()]));
        assert_eq!(turns.listed().map(<[String]>::len), Some(2));
        assert_eq!(turns.fold_mode(), FoldMode::TurnsOnly);
        assert!(turns.admits(MESSAGE) && turns.admits("claim") && !turns.admits("event"));
        let both = AskedKinds::new(Some(vec![TURN.into(), MESSAGE.into()]));
        assert_eq!(both.fold_mode(), FoldMode::Fold);
        assert!(AskedKinds::new(Some(vec!["session".into()])).admits("session"));
    }

    /// Rows 11 and 12 are messages of turn 1; row 13 a message whose turn is refused; row 2 a claim.
    fn fold(only_turns: bool) -> impl FnMut(&u32) -> Folded<u32> {
        move |row| match row {
            11 | 12 => Folded::Turn(1),
            13 if only_turns => Folded::Dropped,
            _ => Folded::Itself,
        }
    }

    #[test]
    fn messages_fold_into_their_turn_at_its_best_place_with_their_evidence() {
        let mut rows = vec![(12_u32, 0.9), (2, 0.8), (11, 0.7), (1, 0.6), (13, 0.5)];
        let mut evidence = HashMap::from([
            (12_u32, vec![(ScorePart::Words, 3.0)]),
            (11, vec![(ScorePart::Words, 5.0), (ScorePart::Vector, 0.4)]),
            (1, vec![(ScorePart::Vector, 0.6)]),
        ]);
        let cited = fold_messages_into_turns(&mut rows, &mut evidence, fold(false));
        assert_eq!(rows, vec![(1, 0.9), (2, 0.8), (13, 0.5)]);
        assert_eq!(cited[&1], vec![12, 11]);
        assert_eq!(evidence[&1], vec![(ScorePart::Vector, 0.6), (ScorePart::Words, 5.0)]);
        let mut only_turns = vec![(13_u32, 0.5), (2, 0.4)];
        let _ = fold_messages_into_turns(&mut only_turns, &mut HashMap::new(), fold(true));
        assert_eq!(only_turns, vec![(2, 0.4)]);
    }

    #[test]
    fn the_rows_holding_enough_distinct_results_count_what_the_fold_makes() {
        let rows = [11_u32, 12, 13, 2, 1];
        assert_eq!(rows_holding_distinct_results(&rows, 2, fold(false)), Some(3));
        assert_eq!(rows_holding_distinct_results(&rows, 2, fold(true)), Some(4));
        assert_eq!(rows_holding_distinct_results(&rows, 4, fold(false)), None);
        assert_eq!(rows_holding_distinct_results(&rows, 0, fold(false)), Some(0));
    }
}
