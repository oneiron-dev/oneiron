// PORTED FROM crates/oneiron/src/booking/solver/interval.rs @ fc850abbb26
//! Half-open spans of UTC seconds, `[start, end)`, and their algebra.
//!
//! Every span that crosses a solver stage is half-open. A window a caller hands in is inclusive on both ends and is
//! converted exactly once, by [`half_open_of_inclusive`]; the read of busy time is asked with [`inclusive_of`].

use serde::{Deserialize, Serialize};

use crate::refusal::BookingRefusal;

/// A half-open span of UTC seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Span {
    pub start: u64,
    pub end: u64,
}

impl Span {
    #[must_use]
    pub const fn new(start: u64, end: u64) -> Self {
        Self { start, end }
    }
}

/// An inclusive span (`end` is the last second in it) as a half-open one.
///
/// # Errors
/// `InvalidConstraint` when the inclusive span ends at the last representable second.
pub fn half_open_of_inclusive(start: u64, end_inclusive: u64) -> Result<Span, BookingRefusal> {
    let end = end_inclusive.checked_add(1).ok_or_else(|| {
        BookingRefusal::InvalidConstraint("solve window ends at the last representable second".to_owned())
    })?;
    Ok(Span { start, end })
}

/// A half-open span as the inclusive `(start, end)` pair the busy read is asked with.
#[must_use]
pub const fn inclusive_of(span: Span) -> (u64, u64) {
    (span.start, span.end.saturating_sub(1))
}

#[must_use]
pub fn intersect(left: Span, right: Span) -> Option<Span> {
    let start = left.start.max(right.start);
    let end = left.end.min(right.end);
    (start < end).then_some(Span { start, end })
}

#[must_use]
pub const fn overlaps(left: Span, right: Span) -> bool {
    left.start < right.end && right.start < left.end
}

/// Sorts and merges overlapping or touching spans; empty spans go.
pub fn normalize(spans: &mut Vec<Span>) {
    spans.retain(|span| span.start < span.end);
    spans.sort_unstable();
    let mut merged: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans.iter().copied() {
        match merged.last_mut() {
            Some(open) if span.start <= open.end => open.end = open.end.max(span.end),
            _ => merged.push(span),
        }
    }
    *spans = merged;
}

/// Removes every blocker from `mask` and returns the normalized remainder.
///
/// One sweep over both lists once each is sorted (the old code compared every range with every blocker).
#[must_use]
pub fn subtract(mut mask: Vec<Span>, mut blockers: Vec<Span>) -> Vec<Span> {
    normalize(&mut mask);
    normalize(&mut blockers);
    let mut remaining = Vec::with_capacity(mask.len());
    let mut next_blocker = 0;
    for range in mask {
        // Blockers that end before this range starts end before every later range too.
        while next_blocker < blockers.len() && blockers[next_blocker].end <= range.start {
            next_blocker += 1;
        }
        let mut cursor = range.start;
        let mut index = next_blocker;
        while index < blockers.len() && blockers[index].start < range.end {
            let blocker = blockers[index];
            if cursor < blocker.start {
                remaining.push(Span { start: cursor, end: blocker.start });
            }
            cursor = cursor.max(blocker.end);
            index += 1;
        }
        if cursor < range.end {
            remaining.push(Span { start: cursor, end: range.end });
        }
    }
    normalize(&mut remaining);
    remaining
}

/// Whether any span of the normalized list `sorted` overlaps `span`: a search, not a scan. (A normalized list
/// holds no empty span.)
#[must_use]
pub fn overlaps_any(sorted: &[Span], span: Span) -> bool {
    let first_ending_after = sorted.partition_point(|candidate| candidate.end <= span.start);
    sorted.get(first_ending_after).is_some_and(|candidate| candidate.start < span.end)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// The old rule, compared range by range, as the reference the sweep must equal.
    fn subtract_by_pairs(mask: Vec<Span>, blockers: &[Span]) -> Vec<Span> {
        let mut remaining = mask;
        for blocker in blockers {
            let mut next = Vec::new();
            for range in remaining {
                if !overlaps(range, *blocker) {
                    next.push(range);
                    continue;
                }
                if range.start < blocker.start {
                    next.push(Span::new(range.start, blocker.start));
                }
                if blocker.end < range.end {
                    next.push(Span::new(blocker.end, range.end));
                }
            }
            remaining = next;
        }
        normalize(&mut remaining);
        remaining
    }

    fn spans() -> impl Strategy<Value = Vec<Span>> {
        proptest::collection::vec((0u64..200, 0u64..40).prop_map(|(start, len)| Span::new(start, start + len)), 0..12)
    }

    proptest! {
        #[test]
        fn subtract_by_sweep_equals_subtract_by_pairs(mask in spans(), blockers in spans()) {
            prop_assert_eq!(subtract(mask.clone(), blockers.clone()), subtract_by_pairs(mask, &blockers));
        }

        #[test]
        fn overlaps_any_equals_a_scan_of_non_empty_spans(list in spans(), probe in (0u64..200, 1u64..40)) {
            let list: Vec<Span> = list.into_iter().filter(|span| span.start < span.end).collect();
            let mut sorted = list.clone();
            normalize(&mut sorted);
            let span = Span::new(probe.0, probe.0 + probe.1);
            prop_assert_eq!(overlaps_any(&sorted, span), list.iter().any(|item| overlaps(*item, span)));
        }
    }

    #[test]
    fn normalize_merges_touching_spans_and_drops_empty_ones() {
        let mut spans = vec![Span::new(5, 9), Span::new(1, 5), Span::new(7, 7), Span::new(12, 14)];
        normalize(&mut spans);
        assert_eq!(spans, vec![Span::new(1, 9), Span::new(12, 14)]);
    }

    #[test]
    fn an_inclusive_window_ending_at_the_last_second_is_refused() {
        assert!(half_open_of_inclusive(0, u64::MAX).is_err());
        assert_eq!(half_open_of_inclusive(3, 9), Ok(Span::new(3, 10)));
        assert_eq!(inclusive_of(Span::new(3, 10)), (3, 9));
    }
}
