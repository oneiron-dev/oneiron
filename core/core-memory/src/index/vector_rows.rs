//! The vector graph of one embedding space as rows of the Store: the port of the kernel
//! ([`super::vector_graph`]) over a view, and the upkeep that links a vector's node when the
//! vector is written and takes it out when the vector goes.
//!
//! A node is a row of [`TABLE_VECTOR_NODE`], keyed by the space and then by the encoded key of the
//! row the vector is of; its body is the list of its neighbours. The entry point is the first node
//! of the space by key, so no row is shared by every writer of a space. A node row names rows its
//! reader may not see, so it is given to no pack ([`super::entry_of`] reads none): behind a
//! narrowed view a space has no graph and the scan answers.

use super::vector::{VectorEntry, vector_key};
use super::vector_graph::{self as kernel, GraphRead, Node, Sizes};
use super::TABLE_VECTOR_NODE;
use crate::stored::Body;
use core_base::fingerprint::Id;
use core_rows::scope::Place;
use core_rows::store::{Batch, Expectation, Expected, RowKey, View, Want};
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
            None => self.view.get(&vector_key(node)).and_then(|row| row.body::<VectorEntry>()).filter(|e| e.space == self.space).map(|e| e.vector),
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

    /// The first node by key that the graph holds now, `but` left out.
    fn first_node(&self, but: Option<&[u8]>) -> Option<Node> {
        let live = |node: &[u8]| Some(node) != but;
        let stored = self
            .view
            .scan_range(&TABLE_VECTOR_NODE, &self.prefix, None, self.lists.len() + 2)
            .into_iter()
            .filter_map(|(key, _)| key.strip_prefix(self.prefix.as_slice()).map(<[u8]>::to_vec))
            .find(|node| live(node) && !self.lists.contains_key(node));
        let changed = self.lists.iter().find(|(node, list)| list.is_some() && live(node)).map(|(node, _)| node.clone());
        match (stored, changed) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// How many nodes the stored graph holds, counted up to `most`.
    pub(super) fn nodes_up_to(&self, most: usize) -> usize {
        self.view.scan_range(&TABLE_VECTOR_NODE, &self.prefix, None, most).into_iter().filter(|(key, _)| key.starts_with(&self.prefix)).count()
    }

    /// Links the node of `row` with `vector` (a node already there is taken out and put again).
    pub(super) fn link(&mut self, row: &[u8], vector: Vec<f32>, place: Place) {
        self.vectors.insert(row.to_vec(), Some(vector.clone()));
        self.places.insert(row.to_vec(), place);
        let change = kernel::insert(self, Sizes::DEFAULT, row, &vector);
        self.lists.extend(change.lists);
    }

    /// Takes the node of `row` out. Each node that was linked to it is put again, so that what the
    /// gone node held together is linked through the nearest that are left.
    pub(super) fn unlink(&mut self, row: &[u8]) {
        let Some(former) = self.neighbours(row) else { return };
        let change = kernel::delete(self, row);
        self.lists.extend(change.lists);
        self.vectors.insert(row.to_vec(), None);
        for node in former {
            if let Some(vector) = self.vector(&node) {
                let change = kernel::insert(self, Sizes::DEFAULT, &node, &vector);
                self.lists.extend(change.lists);
            }
        }
    }

    /// The changed lists onto `batch`: each row it read is expected as it was, so a batch built on
    /// a moment another change of the graph has passed is refused as stale.
    pub(super) fn onto(self, mut batch: Batch) -> Batch {
        for (node, list) in self.lists {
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
