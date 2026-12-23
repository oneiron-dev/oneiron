// PORTED FROM crates/oneiron/src/merge_queue/staging.rs @ fc850abbb26
//! Staging in windows: which paths a batch stages.
//! Rules over values: no row, no view, no clock and no Setting inside.

use crate::forms::StagedPath;

/// The width of a path mask: the most proposals one batch holds. A fact of the stored form (`StagedPath::mask` is
/// a `u64` whose all-ones value is kept free), not a policy: a longer line is split into batches.
pub const MASK_WIDTH: usize = 63;

/// The window width every rule over a batch's paths uses: the handed-in width, at least 1. One window over the
/// whole batch is the widest there is: a batch holds no more changes than a mask ([`MASK_WIDTH`]).
pub(crate) fn window_width(width: usize) -> usize {
    width.clamp(1, MASK_WIDTH)
}

/// Whether this machine has memory for the paths of a batch of `count` proposals in windows of `width`: a window
/// of `w` proposals has `2^w - 1` of them.
pub(crate) fn paths_fit(count: usize, width: usize) -> bool {
    let (count, width) = (count.min(MASK_WIDTH), window_width(width));
    let windows = (0..count)
        .step_by(width)
        .map(|start| width.min(count - start));
    let paths = windows.map(|span| (1_usize << span) - 1).sum();
    Vec::<StagedPath>::new().try_reserve_exact(paths).is_ok()
}

/// The masks a batch of `count` proposals stages, ascending: for each window of `width` proposals, every nonempty
/// subset of it with every earlier window whole. Up to one window, every nonempty subset; the last mask is the
/// full batch, and every landed prefix is one of them. `width` is the value of `queue.speculation.width`.
pub fn speculative_masks(count: usize, width: usize) -> Vec<u64> {
    let (count, width) = (count.min(MASK_WIDTH), window_width(width));
    let mut masks = Vec::new();
    for start in (0..count).step_by(width) {
        let prefix = (1_u64 << start) - 1;
        let span = width.min(count - start);
        masks.extend((1..(1_u64 << span)).map(|subset| prefix | (subset << start)));
    }
    masks
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// FIX 9948: every nonempty subset of one window over every earlier window whole; the last mask is the full
        /// batch; every landed prefix is a mask; the width is the value handed in, at least 1.
        #[test]
        fn a_batch_stages_every_subset_of_one_window_over_earlier_windows_whole_fix_9948(count in 0_usize..80, width in 0_usize..12) {
            let masks = speculative_masks(count, width);
            prop_assert_eq!(window_width(width), width.max(1));
            let (count, width) = (count.min(MASK_WIDTH), window_width(width));
            prop_assert!(masks.windows(2).all(|pair| pair[0] < pair[1]));
            let expected: usize = (0..count).step_by(width).map(|start| (1_usize << width.min(count - start)) - 1).sum();
            prop_assert_eq!(masks.len(), expected);
            if count > 0 {
                let full = (1_u64 << count) - 1;
                prop_assert_eq!(masks.last().copied(), Some(full));
                for landed in 1..=count {
                    prop_assert!(masks.contains(&((1_u64 << landed) - 1)));
                }
            }
            for mask in &masks {
                let top = 63 - mask.leading_zeros() as usize;
                let start = top / width * width;
                prop_assert_eq!(mask & ((1_u64 << start) - 1), (1_u64 << start) - 1);
            }
        }
    }
}
