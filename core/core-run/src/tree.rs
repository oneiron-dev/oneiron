// PORTED FROM crates/oneiron/src/run_tree/mod.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/run_tree/render.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/run_tree/adapter.rs @ fc850abbb26
//! The run tree: a root and the work its tries started, as a view over the work rows. It is not a
//! second state: the index `run.child` (the root, then the child) is written in the commit that
//! makes the child and travels with the child's row, and every view here is read from one view of
//! the vault, so a page is one committed moment.
//!
//! Kept from the old tree: the order is fixed (the children by their ids); one root's tree reads
//! that root's children and no other row; a child whose root this copy does not hold is still
//! shown, with no root; nothing recurses. Not brought: the walk that repairs a cycle or a chain of
//! parents (a child's root is always a root here, so the tree has two levels and no cycle), and
//! the rendering of events, which is a lens over receipts.

use crate::rows::{WorkRow, in_form, read_row, read_work};
use crate::{KIND_CHILD, TABLE_CHILD, WorkId};
use core_base::register::Refusal;
use core_rows::scope::Place;
use core_rows::store::{Draft, RowKey, View};

fn child_key(root: WorkId, child: WorkId) -> RowKey {
    let mut key = root.0.to_stored().to_vec();
    key.extend_from_slice(&child.0.to_stored());
    RowKey::new(TABLE_CHILD, key)
}

/// The index entry of a child under its root, put in the commit that makes the child's row.
pub(crate) fn child_draft(place: Place, root: WorkId, child: WorkId) -> Result<Draft, Refusal> {
    in_form(child_key(root, child), KIND_CHILD, place, &child)
}

/// The smallest key after every key that starts with `prefix`; `None`: no key is after them.
fn after_prefix(prefix: &[u8]) -> Option<Vec<u8>> {
    let last = prefix.iter().rposition(|byte| *byte != u8::MAX)?;
    let mut after = prefix[..=last].to_vec();
    after[last] += 1;
    Some(after)
}

/// The children of `root`, at most `limit` of them after the child `after` (`None`: from the
/// first), in the order of their ids: one range of the index, and no work row is read.
pub fn children_of(view: &dyn View, root: WorkId, after: Option<WorkId>, limit: usize) -> Vec<WorkId> {
    let prefix = root.0.to_stored();
    let from = match after {
        // The key just after the child's own: the page goes on behind it.
        Some(after) => [&child_key(root, after).key[..], &[0]].concat(),
        None => prefix.to_vec(),
    };
    view.scan_range(&TABLE_CHILD, &from, after_prefix(&prefix).as_deref(), limit)
        .into_iter()
        .filter_map(|(_, row)| read_row(&row))
        .collect()
}

/// One page of the run tree of a root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunTree {
    /// The root's row; `None` when this copy does not hold it: its children are shown all the same.
    pub root: Option<WorkRow>,
    /// The children of this page, in the order of their ids. A child whose row this copy does not
    /// hold is left out.
    pub children: Vec<WorkRow>,
    /// The child to ask the next page after; `None`: this page ends the list.
    pub next_after: Option<WorkId>,
}

/// The run tree of `root`, one page of at most `limit` children after the child `after`. Read
/// from one view: the pages of one view together are every child exactly once, in order, and only
/// the rows of this root and of the children of the page are read.
pub fn run_tree(view: &dyn View, root: WorkId, after: Option<WorkId>, limit: usize) -> RunTree {
    let mut listed = children_of(view, root, after, limit.saturating_add(1));
    let more = listed.len() > limit;
    listed.truncate(limit);
    RunTree {
        root: read_work(view, root),
        next_after: listed.last().copied().filter(|_| more),
        children: listed.into_iter().filter_map(|child| read_work(view, child)).collect(),
    }
}
