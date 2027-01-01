//! The older rents of the pack `gpu` (`gpu.box.rent`) stand beside these, on lines of their own. A line both draw on
//! would be counted by neither.

use forms_compute::LineRef;
use std::collections::BTreeSet;

/// The lines both draw on. Any at all blocks a new admission on it (`compute.unmanaged_overlap`).
pub fn shared_lines(ours: &[LineRef], older: &[LineRef]) -> BTreeSet<LineRef> {
    let older: BTreeSet<&LineRef> = older.iter().collect();
    ours.iter()
        .filter(|line| older.contains(line))
        .copied()
        .collect()
}
