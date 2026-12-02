// PORTED FROM crates/oneiron/src/compaction/driver/request.rs, driver/log.rs, epoch/lineage.rs (lines 141 to 179), carry.rs @ fc850abbb26
//! The rules a fold's request is sealed by, before any model call: its window covers every distinct turn in the log's
//! order with no gap, it starts at the next turn after the epoch before it (so a window read before another fold
//! landed over its turns is refused here), and a re-seal (a turn read in pieces is judged on its entry) keeps every
//! message and only adds the rows its new texts were read from. Also the order of the references an epoch carries:
//! the first highest, at most 64, each distinct.
//!
//! Pure: turn numbers, the prior epoch's last turn and the keys are handed in.

/// The most references one epoch carries (the default of the Setting `fold.carry_refs`).
pub const MAX_CARRIED_REFS: usize = 64;
/// How much lower each carried reference's weight is than the one before it: the first weighs 1.0, the 64th 1/64,
/// and every step is exact in `f32`.
const CARRY_WEIGHT_STEP: f32 = 1.0 / 64.0;

/// Why a request was not sealed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealRefusal {
    /// The window carries no turn.
    EmptyWindow,
    /// The window's turns are not in order or leave a gap.
    TurnsNotContiguous,
    /// The prior epoch ends at the last turn a number can name.
    BoundaryExhausted,
    /// The window does not start at the turn after the prior epoch's last.
    NotAtNextBoundary,
    /// A re-seal changes how many messages the window holds.
    ResealChangesMessages,
    /// A run's log fold needs a watermark that names a step.
    NoPositionedWatermark,
    /// The window runs past the watermark.
    PastWatermark,
    /// A pin is blank or does not occur word for word in the window.
    PinNotInWindow,
}

impl SealRefusal {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EmptyWindow => "fold window carries no messages",
            Self::TurnsNotContiguous => "fold window turns must be ordered and contiguous",
            Self::BoundaryExhausted => "fold turn boundary is exhausted",
            Self::NotAtNextBoundary => "fold window does not start at the next durable turn boundary",
            Self::ResealChangesMessages => "a re-sealed window keeps its messages",
            Self::NoPositionedWatermark => "a log request needs a positioned watermark",
            Self::PastWatermark => "fold window runs past the watermark",
            Self::PinNotInWindow => "a verbatim pin does not occur in the window",
        }
    }
}

/// The span `(first, last)` of a window whose messages carry `turns`, in order: each the same turn as the one before
/// or the next one.
pub fn window_span(turns: &[u64]) -> Result<(u64, u64), SealRefusal> {
    let (&first, rest) = turns.split_first().ok_or(SealRefusal::EmptyWindow)?;
    let mut last = first;
    for &turn in rest {
        if turn != last && last.checked_add(1) != Some(turn) {
            return Err(SealRefusal::TurnsNotContiguous);
        }
        last = turn;
    }
    Ok((first, last))
}

/// Whether a window starting at `turn_start` continues the lineage whose last epoch ended at `prior_turn_end`.
/// Checked when the request is sealed and again when its epoch lands.
pub fn check_epoch_boundary(prior_turn_end: Option<u64>, turn_start: u64) -> Result<(), SealRefusal> {
    let Some(end) = prior_turn_end else {
        return Ok(());
    };
    let next = end.checked_add(1).ok_or(SealRefusal::BoundaryExhausted)?;
    if turn_start == next { Ok(()) } else { Err(SealRefusal::NotAtNextBoundary) }
}

/// The checks of a run's log request (driver/log.rs): the watermark names a step, the window (`(turn, text)` in
/// order) does not run past it, and every pin is not blank and occurs word for word in some turn. Answers the step the
/// fold completes through: a window cut short of the watermark (a writer that takes less) completes only through its
/// last step, so the same position crosses again for the rest.
pub fn check_log_window(window: &[(u64, &str)], pins: &[String], watermark_turn: Option<u64>) -> Result<u64, SealRefusal> {
    let stop = watermark_turn.ok_or(SealRefusal::NoPositionedWatermark)?;
    if window.last().is_some_and(|(turn, _)| *turn > stop) {
        return Err(SealRefusal::PastWatermark);
    }
    check_pins_in_window(window, pins)?;
    Ok(window.last().map_or(stop, |(turn, _)| (*turn).min(stop)))
}

/// Every pin is not blank and occurs word for word in some turn of the window (a fold of a span, and a run's log).
pub fn check_pins_in_window(window: &[(u64, &str)], pins: &[String]) -> Result<(), SealRefusal> {
    if pins.iter().any(|pin| pin.trim().is_empty() || !window.iter().any(|(_, text)| text.contains(pin.as_str()))) {
        return Err(SealRefusal::PinNotInWindow);
    }
    Ok(())
}

/// The sources a request is sealed with: each once, in the order first named. Never cut (FIX 9732): for a run's log
/// they are the erase and disclosure fence.
#[must_use]
pub fn distinct_sources<K: Ord + Copy>(sources: impl IntoIterator<Item = K>) -> Vec<K> {
    let mut seen = std::collections::BTreeSet::new();
    sources.into_iter().filter(|id| seen.insert(*id)).collect()
}

/// A sealed window's texts replaced by `texts`, in order, and each of `read_from` the new texts were also read from
/// added once to its `sources`. Refused when the count of messages would change.
pub fn reseal_texts<K: PartialEq + Copy>(
    window: &mut [String],
    sources: &mut Vec<K>,
    texts: Vec<String>,
    read_from: &[K],
) -> Result<(), SealRefusal> {
    if texts.len() != window.len() {
        return Err(SealRefusal::ResealChangesMessages);
    }
    for (message, text) in window.iter_mut().zip(texts) {
        *message = text;
    }
    for row in read_from {
        if !sources.contains(row) {
            sources.push(*row);
        }
    }
    Ok(())
}

/// The references an epoch carries from `refs`, each with its weight, the first highest: each distinct reference
/// that `is_live` (stored, not erased, not withdrawn; one that is not is passed by), at most `MAX_CARRIED_REFS`.
pub fn carried_with_weights<K: Ord + Copy>(refs: &[K], is_live: impl Fn(&K) -> bool) -> Vec<(K, f32)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut weight = 1.0_f32;
    let mut carried = Vec::new();
    for row in refs {
        if carried.len() == MAX_CARRIED_REFS {
            break;
        }
        if !seen.insert(*row) || !is_live(row) {
            continue;
        }
        carried.push((*row, weight));
        weight -= CARRY_WEIGHT_STEP;
    }
    carried
}

/// The carried references read back in order (weight highest first, then key), or `None` for more than
/// `MAX_CARRIED_REFS`, which no landing writes.
#[must_use]
pub fn carried_order<K: Ord + Copy>(mut carried: Vec<(f32, K)>) -> Option<Vec<K>> {
    if carried.len() > MAX_CARRIED_REFS {
        return None;
    }
    carried.sort_by(|left, right| right.0.total_cmp(&left.0).then(left.1.cmp(&right.1)));
    Some(carried.into_iter().map(|(_, row)| row).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_covers_every_turn_in_order_with_no_gap() {
        assert_eq!(window_span(&[3, 3, 4, 5, 5]), Ok((3, 5)));
        assert_eq!(window_span(&[]), Err(SealRefusal::EmptyWindow));
        assert_eq!(window_span(&[3, 5]), Err(SealRefusal::TurnsNotContiguous));
        assert_eq!(window_span(&[4, 3]), Err(SealRefusal::TurnsNotContiguous));
    }

    #[test]
    fn fix_5029_a_window_read_before_another_fold_landed_is_refused_before_any_call() {
        assert_eq!(check_epoch_boundary(None, 7), Ok(()));
        assert_eq!(check_epoch_boundary(Some(6), 7), Ok(()));
        assert_eq!(check_epoch_boundary(Some(8), 7), Err(SealRefusal::NotAtNextBoundary));
        assert_eq!(check_epoch_boundary(Some(u64::MAX), 0), Err(SealRefusal::BoundaryExhausted));
    }

    #[test]
    fn a_run_log_window_stops_at_the_watermark_holds_its_pins_and_a_short_window_completes_through_its_last_step() {
        let window = [(3, "alpha beta"), (4, "gamma")];
        let pins = vec!["beta".to_owned()];
        assert_eq!(check_log_window(&window, &pins, Some(9)), Ok(4));
        assert_eq!(check_log_window(&window, &pins, Some(4)), Ok(4));
        assert_eq!(check_log_window(&window, &pins, Some(3)), Err(SealRefusal::PastWatermark));
        assert_eq!(check_log_window(&window, &pins, None), Err(SealRefusal::NoPositionedWatermark));
        assert_eq!(check_log_window(&window, &["delta".to_owned()], Some(9)), Err(SealRefusal::PinNotInWindow));
        assert_eq!(check_pins_in_window(&window, &[" ".to_owned()]), Err(SealRefusal::PinNotInWindow));
        assert_eq!(distinct_sources([3, 1, 3, 2, 1]), vec![3, 1, 2]);
    }

    #[test]
    fn a_reseal_keeps_its_messages_and_adds_each_new_source_once() {
        let mut window = vec!["turn".to_owned()];
        let mut sources = vec![1, 2];
        assert_eq!(reseal_texts(&mut window, &mut sources, vec!["a".to_owned(), "b".to_owned()], &[3]), Err(SealRefusal::ResealChangesMessages));
        reseal_texts(&mut window, &mut sources, vec!["entry".to_owned()], &[2, 3, 3]).expect("resealed");
        assert_eq!((window, sources), (vec!["entry".to_owned()], vec![1, 2, 3]));
    }

    #[test]
    fn an_epoch_carries_at_most_64_distinct_live_references_the_first_highest() {
        let refs: Vec<u32> = (0..100).chain([0, 1]).collect();
        let carried = carried_with_weights(&refs, |row| row % 10 != 9);
        assert_eq!(carried.len(), MAX_CARRIED_REFS);
        assert_eq!(carried[0], (0, 1.0));
        assert_eq!(carried[63].1, 1.0 / 64.0);
        assert!(carried.iter().all(|(row, _)| row % 10 != 9));
        let back = carried_order(carried.iter().map(|(row, weight)| (*weight, *row)).rev().collect()).expect("in bound");
        assert_eq!(back, carried.iter().map(|(row, _)| *row).collect::<Vec<_>>());
        assert_eq!(carried_order((0..65).map(|i| (1.0, i)).collect()), None);
    }
}
