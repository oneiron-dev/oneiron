//! A node key combines the embedding space and encoded source row. The
//! first key in the space is the entry point. Neighbour lists may name
//! hidden rows, so a Gate-narrowed view withholds the graph and uses a scan.
//!
//! Removal deletes only the row's node. Searches skip missing neighbours,
//! bounded by `Sizes::neighbours_max` per list. The next fill rewrites each
//! affected list at the version it read and drops obsolete references.
//!
//! There is no shared graph root left after the final erasure (ME-10).
//! Two simultaneous first fills can therefore produce disconnected nodes.
//! The Gate drains a space's markers one commit at a time.

use super::vector::vector_key;
use super::vector_codec::VectorRow;
use super::vector_graph::{self as kernel, GraphRead, Node, Sizes};
use super::TABLE_VECTOR_NODE;
use crate::stored::Body;
use core_base::fingerprint::Id;
use core_rows::scope::Place;
use core_rows::store::{Batch, Expectation, Expected, ROWS_A_LOOK, RowKey, View, Want};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The neighbours of one node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeEntry {
    pub neighbours: Vec<Node>,
}

/// The key of the node of `row` (its encoded key) in the graph of `space`.
pub fn node_key(space: &Id, row: &[u8]) -> RowKey {
    let mut key = space.to_stored().to_vec();
    key.extend_from_slice(row);
    RowKey::new(TABLE_VECTOR_NODE, key)
}

/// The want that takes the node of `row` out of the graph of `space`, read from nothing: a list
/// that names it is mended by a later fill (the crate's notes, cw4-1).
pub fn node_gone(space: &Id, row: &[u8]) -> Want {
    Want::Delete(node_key(space, row))
}

/// The end of the key range of `prefix`: the first key after every key that starts with it.
fn range_end(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut end = prefix.to_vec();
    while let Some(last) = end.pop() {
        if last < u8::MAX {
            end.push(last + 1);
            return Some(end);
        }
    }
    None
}

/// The graph of one space as a batch sees it: the rows of the view, under the lists and vectors
/// the batch has changed so far.
pub(super) struct SpaceGraph<'v> {
    view: &'v dyn View,
    space: Id,
    prefix: Vec<u8>,
    lists: BTreeMap<Node, Option<Vec<Node>>>,
    vectors: BTreeMap<Node, Option<Vec<f32>>>,
    places: BTreeMap<Node, Place>,
}

impl GraphRead for SpaceGraph<'_> {
    fn neighbours(&self, node: &[u8]) -> Option<Vec<Node>> {
        match self.lists.get(node) {
            Some(changed) => changed.clone(),
            None => self.view.get(&node_key(&self.space, node)).and_then(|row| row.body::<NodeEntry>()).map(|e| e.neighbours),
        }
    }
    fn vector(&self, node: &[u8]) -> Option<Vec<f32>> {
        match self.vectors.get(node) {
            Some(changed) => changed.clone(),
            None => self.view.get(&vector_key(node))
                .as_ref()
                .and_then(VectorRow::read)
                .filter(|e| e.space == self.space)
                .map(|e| e.vector.decode()),
        }
    }
    fn entry(&self) -> Option<Node> {
        self.first_node(None)
    }
    fn first_node_but(&self, node: &[u8]) -> Option<Node> {
        self.first_node(Some(node))
    }
}

impl<'v> SpaceGraph<'v> {
    pub(super) fn new(view: &'v dyn View, space: Id) -> SpaceGraph<'v> {
        SpaceGraph { view, space, prefix: space.to_stored().to_vec(), lists: BTreeMap::new(), vectors: BTreeMap::new(), places: BTreeMap::new() }
    }

    /// The stored nodes of the space from the key `from` on, in key order, at most `most` of them.
    /// The range ends at the space's last key, so a view reads no row of another space.
    fn stored_nodes(&self, from: &[u8], most: usize) -> Vec<Node> {
        let end = range_end(&self.prefix);
        self.view
            .scan_range(&TABLE_VECTOR_NODE, from, end.as_deref(), most)
            .into_iter()
            .filter_map(|(key, _)| key.strip_prefix(self.prefix.as_slice()).map(<[u8]>::to_vec))
            .collect()
    }

    /// The first node by key that the graph holds now, `but` left out.
    fn first_node(&self, but: Option<&[u8]>) -> Option<Node> {
        let live = |node: &[u8]| Some(node) != but;
        let stored = self
            .stored_nodes(&self.prefix, self.lists.len() + 2)
            .into_iter()
            .find(|node| live(node) && !self.lists.contains_key(node));
        let changed = self.lists.iter().find(|(node, list)| list.is_some() && live(node)).map(|(node, _)| node.clone());
        match (stored, changed) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// How many nodes the stored graph holds, counted up to `most`; short where the act's deadline cut the count.
    pub(super) fn nodes_up_to(&self, most: usize) -> usize {
        let (mut nodes, mut from) = (0, self.prefix.clone());
        while nodes < most && !self.view.past_deadline() {
            let asked = ROWS_A_LOOK.min(most - nodes);
            let lot = self.stored_nodes(&from, asked);
            nodes += lot.len();
            let Some(last) = lot.last().filter(|_| lot.len() == asked) else { break };
            from = [self.prefix.as_slice(), last.as_slice(), &[0]].concat();
        }
        nodes
    }

    /// The entry point of the stored graph when a search can start there: its vector is of this
    /// space. `None` for an empty graph or an entry whose vector went another way (then the scan
    /// answers).
    pub(super) fn usable_entry(&self) -> Option<Node> {
        self.entry().filter(|node| self.vector(node).is_some())
    }

    /// A move to another space already put a blind delete in the batch. Hide
    /// both the old node and its vector while linking other rows in this space.
    pub(super) fn exclude(&mut self, node: Node) {
        self.lists.insert(node.clone(), None);
        self.vectors.insert(node, None);
    }

    /// Links the node of `row` with `vector` (a node already there is taken out and put again).
    /// Every list it rewrites loses the names of rows that have no vector of this space any more:
    /// the lazy mend of a removal (the module's notes).
    pub(super) fn link(&mut self, row: &[u8], vector: Vec<f32>, place: Place) {
        self.vectors.insert(row.to_vec(), Some(vector.clone()));
        self.places.insert(row.to_vec(), place);
        let change = kernel::insert(self, Sizes::DEFAULT, row, &vector);
        for (node, list) in change.lists {
            let list = list.map(|mut names| {
                // Testing membership must not clone every vector already in this batch.
                names.retain(|name| match self.vectors.get(name) {
                    Some(vector) => vector.is_some(),
                    None => self.vector(name).is_some(),
                });
                names
            });
            self.lists.insert(node, list);
        }
    }

    /// The changed lists onto `batch`: each row it read is expected as it was, so a batch built on
    /// a moment another change of the graph has passed is refused as stale.
    pub(super) fn onto(self, mut batch: Batch) -> Batch {
        for (node, list) in self.lists {
            if list.is_none() && matches!(self.vectors.get(&node), Some(None)) {
                continue; // Already deleted by the move, not a list to write or expect.
            }
            let key = node_key(&self.space, &node);
            let stored = self.view.get(&key);
            if list.is_none() && stored.is_none() {
                continue;
            }
            let is = stored.as_ref().map_or(Expected::Absent, |row| Expected::Version(row.version()));
            batch.expects.push(Expectation { key: key.clone(), is });
            match list {
                Some(neighbours) => {
                    let place = self.places.get(&node).copied().or(stored.map(|row| row.place));
                    let Some(place) = place else { continue };
                    batch.wants.push(Want::Put(crate::stored::draft(key, TABLE_VECTOR_NODE, place, &NodeEntry { neighbours })));
                }
                None => batch.wants.push(Want::Delete(key)),
            }
        }
        batch
    }
}
