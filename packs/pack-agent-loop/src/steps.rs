//! Where a step row is kept and how a page of steps is cut: values in, values out.

use crate::kinds;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;

/// Which of a step's two parts a row holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Opened,
    Closed,
}

/// The key of one part of one step: the run's stored id, `/step/`, the step in 8 big-endian bytes, `/o` or `/c`.
/// Keys of one run sort by step, the opened part first.
pub fn step_key(run: &Id, step: u64, half: Half) -> RowKey {
    let mut key = run_prefix(run);
    key.extend_from_slice(&step.to_be_bytes());
    key.extend_from_slice(match half {
        Half::Opened => b"/o",
        Half::Closed => b"/c",
    });
    RowKey { table: kinds::STEP, key }
}

/// The bytes every step row of one run begins with.
pub fn run_prefix(run: &Id) -> Vec<u8> {
    let mut key = run.to_stored().to_vec();
    key.extend_from_slice(b"/step/");
    key
}

/// The page size a read of steps uses: the caller's, else the default; never above the most, never below 1 (a
/// stored 0 reads as 1).
pub fn page_size(asked: Option<u32>, default: i64, most: i64) -> u64 {
    let most = most.max(1) as u64;
    let wanted = asked.map_or(default.max(1) as u64, |size| u64::from(size).max(1));
    wanted.min(most)
}
