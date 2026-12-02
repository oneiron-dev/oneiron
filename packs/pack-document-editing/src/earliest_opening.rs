// PORTED FROM crates/oneiron/src/edit_distance/proposal_text.rs @ fc850abbb26
//! The base of a fork is its causally earliest opening: a later opening marker never replaces it, and
//! openings with no single earliest are refused rather than ordered by actor, moment or machine. The
//! causal order of two versions is the core's handle's answer.

use std::cmp::Ordering;

/// Why no opening is the base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpeningRefusal {
    /// The history holds no opening (old lines 501 to 505).
    NoOpening,
    /// No opening is at or before every other one (old lines 528 to 530); a comparison the core could not
    /// make counts as incomparable, so the history fails closed.
    Incomparable,
}

/// The index of the causally earliest of `openings` (old lines 485 to 531): the first one at or before
/// every other. `compare(a, b)` is the causal order of `a` against `b`, `None` when neither holds the
/// other. Two passes, each linear: a candidate is carried past every opening strictly before it, then
/// checked against all.
pub fn earliest_opening<V>(
    openings: &[V],
    mut compare: impl FnMut(&V, &V) -> Option<Ordering>,
) -> Result<usize, OpeningRefusal> {
    let mut candidate = 0;
    for (index, opening) in openings.iter().enumerate().skip(1) {
        if compare(opening, &openings[candidate]) == Some(Ordering::Less) {
            candidate = index;
        }
    }
    let base = openings.get(candidate).ok_or(OpeningRefusal::NoOpening)?;
    let at_or_before_all = openings
        .iter()
        .all(|other| matches!(compare(base, other), Some(Ordering::Less | Ordering::Equal)));
    if at_or_before_all { Ok(candidate) } else { Err(OpeningRefusal::Incomparable) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Versions as sets of operation ids, ordered by inclusion: a stand-in for the core's causal order.
    fn causal(a: &&[u8], b: &&[u8]) -> Option<Ordering> {
        let a_in_b = a.iter().all(|id| b.contains(id));
        let b_in_a = b.iter().all(|id| a.contains(id));
        match (a_in_b, b_in_a) {
            (true, true) => Some(Ordering::Equal),
            (true, false) => Some(Ordering::Less),
            (false, true) => Some(Ordering::Greater),
            (false, false) => None,
        }
    }

    #[test]
    fn a_later_opening_marker_never_replaces_the_earliest() {
        let openings: [&[u8]; 3] = [&[1, 2, 3], &[1], &[1, 2]];
        assert_eq!(earliest_opening(&openings, causal), Ok(1));
        let first_is_earliest: [&[u8]; 2] = [&[1], &[1, 2]];
        assert_eq!(earliest_opening(&first_is_earliest, causal), Ok(0));
    }

    #[test]
    fn openings_with_no_single_earliest_fail_closed() {
        let concurrent: [&[u8]; 3] = [&[1, 2], &[1, 3], &[1, 2, 3]];
        assert_eq!(earliest_opening(&concurrent, causal), Err(OpeningRefusal::Incomparable));
        assert_eq!(earliest_opening::<&[u8]>(&[], causal), Err(OpeningRefusal::NoOpening));
    }

    #[test]
    fn the_earliest_is_found_wherever_it_stands() {
        let openings: [&[u8]; 5] = [&[1, 2, 3, 4], &[1, 2, 5], &[1], &[1, 2], &[1, 9]];
        assert_eq!(earliest_opening(&openings, causal), Ok(2));
    }
}
