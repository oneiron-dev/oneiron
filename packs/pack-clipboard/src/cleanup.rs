// PORTED FROM crates/oneiron/src/clipboard/retention.rs @ fc850abbb26
//! The selection of the clean-up: values in, the clips to remove out. The three arms (by size, by age, by free disk)
//! select oldest first from one snapshot; the larger of the two deficits (size, disk) drives the pass; the clips the
//! age arm selects count toward that target.

use crate::forms::ClipPosition;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeSet;

/// A day on the recording clock, in milliseconds.
pub const DAY_MS: u64 = 86_400_000;

/// What the selection reads of one clip: its position (the recording clock of the machine its capture was applied on, then its id) and its text's length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipMeta {
    pub position: ClipPosition,
    pub text_bytes: u64,
    /// A delete of this clip was already asked for (it waits on a word, or the word was no): the clip stands, so
    /// it is in the total; no arm selects it again, and its bytes cover no part of the target.
    pub asked: bool,
}

/// The person's switches, as the act's Settings hand them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Policy {
    /// The most clip text kept; `None`: the size arm is off. Zero is a real size.
    pub size_bytes: Option<u64>,
    /// Clips older than this many days go; `None`: the age arm is off. Zero is a real age.
    pub age_days: Option<u64>,
    pub low_disk: bool,
    pub low_disk_free_bytes: u64,
}

/// The clips selected, oldest first, and their text's bytes (selected, not freed on disk).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Selection {
    pub clips: Vec<Id>,
    pub text_bytes: u64,
}

/// Selects from `rows` (any order) at the moment `now`. `free_bytes` is the machine's free room as the core hands
/// it in; `None` (not handed in) leaves the disk arm with no deficit.
pub fn select(rows: &[ClipMeta], policy: &Policy, now: Moment, free_bytes: Option<u64>) -> Selection {
    let mut rows = rows.to_vec();
    rows.sort_by_key(|row| row.position);
    let total = rows.iter().fold(0u64, |sum, row| sum.saturating_add(row.text_bytes));
    rows.retain(|row| !row.asked);
    let mut selected = BTreeSet::new();
    let mut text_bytes = 0u64;
    if let Some(days) = policy.age_days {
        let age = days.saturating_mul(DAY_MS);
        for row in &rows {
            if now.0.saturating_sub(row.position.written.0) > age {
                selected.insert(row.position.clip);
                text_bytes = text_bytes.saturating_add(row.text_bytes);
            }
        }
    }
    let size_excess = policy.size_bytes.map_or(0, |max| total.saturating_sub(max));
    let disk_deficit = match (policy.low_disk, free_bytes) {
        (true, Some(free)) => policy.low_disk_free_bytes.saturating_sub(free),
        _ => 0,
    };
    let target = size_excess.max(disk_deficit);
    for row in &rows {
        if text_bytes >= target {
            break;
        }
        if selected.insert(row.position.clip) {
            text_bytes = text_bytes.saturating_add(row.text_bytes);
        }
    }
    let clips = rows.iter().map(|row| row.position.clip).filter(|clip| selected.contains(clip)).collect();
    Selection { clips, text_bytes }
}
