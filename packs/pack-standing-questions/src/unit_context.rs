// PORTED FROM crates/oneiron/src/llm/decision/questions/graph_ask.rs @ fc850abbb26
//! The context one unit is asked over: whether the unit can be asked at all, which of its readable neighbours one
//! answer can rest on (at most so many, found in at most so many looked at, each of at most so many bytes), the
//! notice an answer gives when it left neighbours out, and whether what was read still stands when the answer lands.
//! Also ported here: the neighbour fit of `graph_ask/fit.rs` (lines 56-111) and the neighbour pick of
//! `crates/oneiron/src/claim/scoped_read/graph_reads.rs` (lines 49-113). What the asker may read is the Gate's view;
//! the law that says whether two sources can share one answer is handed in by the spine.

use core_pack_api::rows::memory::EntityId;

/// Default of `standq.ask.neighbours`: readable neighbours one answer may rest on (`MAX_NEIGHBORS`, line 31).
pub const NEIGHBOURS_DEFAULT: u64 = 16;
/// Default of `standq.ask.neighbour_scan`: neighbours looked at to find them (`MAX_NEIGHBOR_SCAN`, line 32).
pub const NEIGHBOUR_SCAN_DEFAULT: u64 = 4_096;
/// Default of `standq.ask.source_bytes`: bytes of one source handed to a decision (`MAX_SOURCE_BYTES`, line 33).
pub const SOURCE_BYTES_DEFAULT: u64 = 1_048_576;

/// Ceilings on the three Settings, whatever their value: they keep the process alive and are no policy.
pub const NEIGHBOURS_AT_MOST: u64 = 4_096;
pub const NEIGHBOUR_SCAN_AT_MOST: u64 = 1 << 20;
pub const SOURCE_BYTES_AT_MOST: u64 = 1 << 30;

/// The bounds of one unit's context, read from the three Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextBounds {
    pub neighbours: usize,
    pub neighbour_scan: usize,
    pub source_bytes: usize,
}

impl ContextBounds {
    /// The bounds from the Settings' values, each held under its ceiling.
    pub fn from_settings(neighbours: u64, neighbour_scan: u64, source_bytes: u64) -> Self {
        let held = |value: u64, ceiling: u64| usize::try_from(value.min(ceiling)).unwrap_or(usize::MAX);
        Self {
            neighbours: held(neighbours, NEIGHBOURS_AT_MOST),
            neighbour_scan: held(neighbour_scan, NEIGHBOUR_SCAN_AT_MOST),
            source_bytes: held(source_bytes, SOURCE_BYTES_AT_MOST),
        }
    }

    /// Whether a source of `len` bytes may be handed to a decision: not empty, and no longer than the bound.
    pub fn admits_source_of(&self, len: usize) -> bool {
        len != 0 && len <= self.source_bytes
    }
}

impl Default for ContextBounds {
    fn default() -> Self {
        Self::from_settings(NEIGHBOURS_DEFAULT, NEIGHBOUR_SCAN_DEFAULT, SOURCE_BYTES_DEFAULT)
    }
}

/// What becomes of one unit before any decision is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitAdmission {
    /// Not shown to the asker, or of a kind no answer reads: told as a missing unit, never as a no.
    Hidden,
    /// Shown but not evaluated (fix 2383): an empty body, a body over the bound, or a source that may inform no
    /// answer (a claim awaiting its owner's answer). It lands nothing and is not counted as a no.
    NotEvaluated,
    /// Asked.
    Asked,
}

/// The unit's admission, in the old order: shown and of an evidence kind, then its body's length (fix 5396: the
/// length of the live revision's own bytes, fix 5398), then whether it may inform an answer.
pub fn unit_admission(shown: bool, evidence_kind: bool, body_len: usize, may_inform: bool, bounds: &ContextBounds) -> UnitAdmission {
    if !shown || !evidence_kind {
        return UnitAdmission::Hidden;
    }
    if !bounds.admits_source_of(body_len) || !may_inform {
        return UnitAdmission::NotEvaluated;
    }
    UnitAdmission::Asked
}

/// The neighbours one answer may be shown, from the unit's outgoing neighbours in the order the read gives them:
/// at most `neighbour_scan` are looked at, so relations that give nothing cannot take a slot beyond the scan; one
/// that is not readable or is of no evidence kind (`body_len` answers `None`), or whose body is empty or over the
/// bound, is passed over; at most `neighbours` are kept.
pub fn pick_neighbours<C>(candidates: impl IntoIterator<Item = C>, body_len: impl Fn(&C) -> Option<usize>, bounds: &ContextBounds) -> Vec<C> {
    let mut kept = Vec::new();
    if bounds.neighbours == 0 {
        return kept;
    }
    for candidate in candidates.into_iter().take(bounds.neighbour_scan) {
        if !body_len(&candidate).is_some_and(|len| bounds.admits_source_of(len)) {
            continue;
        }
        kept.push(candidate);
        if kept.len() >= bounds.neighbours {
            break;
        }
    }
    kept
}

/// How one neighbour sits with the sources folded so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NeighbourFit<Reason> {
    /// It can share one answer with them; the law folded it in.
    Fits,
    /// It cannot, for this reason; the law left the fold as it was.
    Conflicts(Reason),
    /// It changed or went out of reach while judged.
    Changed,
}

/// A neighbour left out of an answer, with why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OmittedNeighbour<Reason> {
    pub id: EntityId,
    pub reason: Reason,
}

/// The neighbours one answer can rest on beside its unit, in the order read, and those it leaves out with why (fix
/// 1711). A unit that bounds no answer on its own (`anchored` false) keeps every neighbour, and its write refuses
/// later as before. Otherwise neighbours are judged in id order, and where two conflict the one judged first wins
/// (the fix's tie-break). `None` when a neighbour changed while judged.
pub fn fit_neighbours<N, Reason>(
    anchored: bool,
    neighbours: Vec<N>,
    id_of: impl Fn(&N) -> EntityId,
    mut judge: impl FnMut(&N) -> NeighbourFit<Reason>,
) -> Option<(Vec<N>, Vec<OmittedNeighbour<Reason>>)> {
    if !anchored {
        return Some((neighbours, Vec::new()));
    }
    let mut order: Vec<usize> = (0..neighbours.len()).collect();
    order.sort_by_key(|&at| id_of(&neighbours[at]));
    let mut left_out = vec![false; neighbours.len()];
    let mut omitted = Vec::new();
    for at in order {
        match judge(&neighbours[at]) {
            NeighbourFit::Fits => {}
            NeighbourFit::Conflicts(reason) => {
                left_out[at] = true;
                omitted.push(OmittedNeighbour { id: id_of(&neighbours[at]), reason });
            }
            NeighbourFit::Changed => return None,
        }
    }
    let kept = neighbours.into_iter().zip(left_out).filter_map(|(neighbour, out)| (!out).then_some(neighbour)).collect();
    Some((kept, omitted))
}

/// What a context that left `omitted` neighbours out tells its answerer (fix 1711).
pub fn omission_notice(omitted: usize) -> String {
    format!("answered using compatible sources; {omitted} neighbours omitted")
}

/// Whether what an answer was read from still stands when it lands: every source read, in order, is still there
/// with the same fingerprint (fix 5396, fix 5398). A missing or changed source makes the unit not evaluated, never a
/// no. `now` holds, for each source read, its fingerprint as it reads now, or `None` when it no longer reads.
pub fn sources_still_stand<F: PartialEq>(read: &[F], now: &[Option<F>]) -> bool {
    read.len() == now.len() && read.iter().zip(now).all(|(then, now)| now.as_ref() == Some(then))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn id(at: u8) -> EntityId {
        EntityId::of(&[&[at]])
    }

    #[test]
    fn the_settings_default_to_the_old_constants_and_stay_under_their_ceilings() {
        let bounds = ContextBounds::default();
        assert_eq!((bounds.neighbours, bounds.neighbour_scan, bounds.source_bytes), (16, 4_096, 1_048_576));
        let huge = ContextBounds::from_settings(u64::MAX, u64::MAX, u64::MAX);
        assert_eq!(huge.neighbours as u64, NEIGHBOURS_AT_MOST);
        assert_eq!(huge.neighbour_scan as u64, NEIGHBOUR_SCAN_AT_MOST);
        assert_eq!(huge.source_bytes as u64, SOURCE_BYTES_AT_MOST);
    }

    #[test]
    fn fix_2383_a_unit_that_cannot_be_evaluated_is_not_asked_and_not_a_no() {
        let bounds = ContextBounds::default();
        assert_eq!(unit_admission(false, true, 10, true, &bounds), UnitAdmission::Hidden);
        assert_eq!(unit_admission(true, false, 10, true, &bounds), UnitAdmission::Hidden);
        assert_eq!(unit_admission(true, true, 0, true, &bounds), UnitAdmission::NotEvaluated);
        assert_eq!(unit_admission(true, true, 1_048_577, true, &bounds), UnitAdmission::NotEvaluated);
        assert_eq!(unit_admission(true, true, 1_048_576, true, &bounds), UnitAdmission::Asked);
        assert_eq!(unit_admission(true, true, 10, false, &bounds), UnitAdmission::NotEvaluated);
    }

    #[test]
    fn the_pick_looks_at_the_scan_and_keeps_at_most_the_bound() {
        let bounds = ContextBounds::from_settings(2, 4, 8);
        // (name, body length or unreadable)
        let candidates = [("a", None), ("b", Some(0)), ("c", Some(9)), ("d", Some(3)), ("e", Some(3)), ("f", Some(3))];
        let kept = pick_neighbours(candidates, |c| c.1, &bounds);
        assert_eq!(kept.iter().map(|c| c.0).collect::<Vec<_>>(), ["d"]);
        let wider = ContextBounds::from_settings(2, 6, 8);
        let kept = pick_neighbours(candidates, |c| c.1, &wider);
        assert_eq!(kept.iter().map(|c| c.0).collect::<Vec<_>>(), ["d", "e"]);
        assert!(pick_neighbours(candidates, |c| c.1, &ContextBounds::from_settings(0, 6, 8)).is_empty());
    }

    #[test]
    fn fix_1711_neighbours_are_judged_in_id_order_and_kept_in_read_order() {
        let (low, mid, high) = {
            let mut three = [id(1), id(2), id(3)];
            three.sort();
            (three[0], three[1], three[2])
        };
        // Read order: high, low, mid. `low` and `high` conflict; `low` is judged first and wins.
        let mut folded: Vec<EntityId> = Vec::new();
        let fit = fit_neighbours(true, vec![high, low, mid], |n| *n, |n| {
            if *n == high && folded.contains(&low) {
                return NeighbourFit::Conflicts("project");
            }
            folded.push(*n);
            NeighbourFit::Fits
        });
        let (kept, omitted) = fit.expect("nothing changed");
        assert_eq!(kept, vec![low, mid]);
        assert_eq!(omitted, vec![OmittedNeighbour { id: high, reason: "project" }]);
        assert_eq!(omission_notice(omitted.len()), "answered using compatible sources; 1 neighbours omitted");
    }

    #[test]
    fn an_unanchored_unit_keeps_every_neighbour_and_a_change_ends_the_fit() {
        let all = vec![id(1), id(2)];
        let fit = fit_neighbours(false, all.clone(), |n| *n, |_| -> NeighbourFit<()> { panic!("not judged") });
        assert_eq!(fit, Some((all.clone(), Vec::new())));
        assert_eq!(fit_neighbours(true, all, |n| *n, |_| NeighbourFit::<()>::Changed), None);
    }

    #[test]
    fn fix_5398_an_answer_lands_only_while_every_source_read_stands() {
        assert!(sources_still_stand(&[1, 2], &[Some(1), Some(2)]));
        assert!(!sources_still_stand(&[1, 2], &[Some(1), Some(3)]));
        assert!(!sources_still_stand(&[1, 2], &[Some(1), None]));
        assert!(!sources_still_stand(&[1, 2], &[Some(1)]));
    }

    proptest! {
        #[test]
        fn the_pick_never_passes_its_bounds(
            lens in proptest::collection::vec(proptest::option::of(0usize..20), 0..64),
            neighbours in 0u64..10, scan in 0u64..80, bytes in 0u64..20,
        ) {
            let bounds = ContextBounds::from_settings(neighbours, scan, bytes);
            let indexed: Vec<(usize, Option<usize>)> = lens.into_iter().enumerate().collect();
            let kept = pick_neighbours(indexed.clone(), |c| c.1, &bounds);
            prop_assert!(kept.len() <= bounds.neighbours);
            for (at, len) in &kept {
                prop_assert!(*at < bounds.neighbour_scan);
                prop_assert!(len.is_some_and(|len| len > 0 && len <= bounds.source_bytes));
            }
        }
    }
}
