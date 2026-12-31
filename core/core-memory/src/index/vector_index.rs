//! Vector backends return Store changes, not side effects. The caller commits
//! them together with its text/version guard and its marker token.

use super::vector::{self, VectorEntry};
use super::vector_codec::{StoredVector, VectorEncoding, VectorRow, VectorRowRef};
use super::vector_rows::{SpaceGraph, node_gone};
use super::{Hit, Narrowing, encode_row_key, finish_hits, remove_entries, vector_key};
use core_base::fingerprint::Id;
use core_rows::store::{Batch, RowKey, View};
use core_scope::ScopeValue;
use std::collections::{BTreeMap, BTreeSet};

/// Matryoshka retrieval: compare this many leading dimensions, then rescore
/// this many candidates in full. Zero in either field disables the funnel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MrlFunnel {
    pub fast_dims: usize,
    pub shortlist_k: usize,
}

impl MrlFunnel {
    pub const fn new(fast_dims: usize, shortlist_k: usize) -> Self {
        Self {
            fast_dims,
            shortlist_k,
        }
    }

    pub fn active(self, dimensions: usize) -> bool {
        self.fast_dims > 0 && self.shortlist_k > 0 && self.fast_dims < dimensions
    }
}

/// A vector index over one snapshot. An implementation must narrow to the
/// reader's scope before cutting its candidates, and never compare spaces.
pub trait VectorIndex {
    /// Insert or replace the vector of an indexed row.
    fn upsert(&self, entry: VectorEntry, encoding: VectorEncoding) -> Batch;
    /// Insert or replace a batch of vectors in one commit, sharing graph state per space.
    fn upsert_many(&self, entries: Vec<VectorEntry>, encoding: VectorEncoding) -> Batch {
        entries.into_iter().fold(Batch::new(), |acc, entry| {
            acc.and(self.upsert(entry, encoding))
        })
    }
    /// Remove the row's index entries, including the vector and its source text.
    fn remove(&self, row: &RowKey) -> Batch;
    /// Positive similarities, best first, ties by row key.
    fn search(
        &self,
        vector: &[f32],
        space: Id,
        top_k: usize,
        funnel: Option<MrlFunnel>,
        scope: &ScopeValue,
    ) -> Vec<Hit>;
}

/// The built-in Store-backed graph with an exact scan for small spaces.
pub struct GraphVectorIndex<'a> {
    view: &'a dyn View,
}

impl<'a> GraphVectorIndex<'a> {
    pub fn new(view: &'a dyn View) -> Self {
        Self { view }
    }

    fn prepare(
        &self,
        encoded: &[u8],
        entry: VectorEntry,
        encoding: VectorEncoding,
    ) -> (VectorRow, Option<Id>) {
        let data = StoredVector::encode(&entry.vector, encoding);
        let row = VectorRow::new(entry.of, entry.text, entry.space, data);
        let left = self
            .view
            .get(&vector_key(encoded))
            .and_then(|old| VectorRowRef::parse(&old.body).map(|v| v.space))
            .filter(|&space| space != row.space);
        (row, left)
    }

    /// Each key occurs once. A held row joins the same graph as a new vector but
    /// needs neither a vector put nor a change to its encoding.
    pub(super) fn link_many(
        &self,
        updates: impl IntoIterator<Item = (Vec<u8>, VectorUpdate)>,
        encoding: VectorEncoding,
        mut batch: Batch,
    ) -> Batch {
        let mut links = BTreeMap::<Id, Vec<(Vec<u8>, VectorRow)>>::new();
        let mut departures = BTreeMap::<Id, Vec<Vec<u8>>>::new();
        for (encoded, update) in updates {
            let row = match update {
                VectorUpdate::Upsert(entry) => {
                    let (row, left) = self.prepare(&encoded, entry, encoding);
                    batch = batch.put(row.draft());
                    if let Some(space) = left {
                        batch.wants.push(node_gone(&space, &encoded));
                        departures.entry(space).or_default().push(encoded.clone());
                    }
                    row
                }
                VectorUpdate::Relink(row) => row,
            };
            links.entry(row.space).or_default().push((encoded, row));
        }
        for (space, rows) in links {
            let mut graph = SpaceGraph::new(self.view, space);
            if let Some(gone) = departures.remove(&space) {
                for node in gone {
                    graph.exclude(node);
                }
            }
            for (encoded, row) in rows {
                graph.link(&encoded, row.vector.decode(), row.of.place);
            }
            batch = graph.onto(batch);
        }
        batch
    }
}

pub(super) enum VectorUpdate {
    Upsert(VectorEntry),
    Relink(VectorRow),
}

impl VectorIndex for GraphVectorIndex<'_> {
    fn upsert(&self, entry: VectorEntry, encoding: VectorEncoding) -> Batch {
        let encoded = encode_row_key(&entry.of.row);
        let (row, left) = self.prepare(&encoded, entry, encoding);
        let mut batch = Batch::new().put(row.draft());
        if let Some(space) = left {
            batch.wants.push(node_gone(&space, &encoded));
        }
        // Link by the values the search will see, including any quantization.
        let mut graph = SpaceGraph::new(self.view, row.space);
        graph.link(&encoded, row.vector.decode(), row.of.place);
        graph.onto(batch)
    }

    fn upsert_many(&self, entries: Vec<VectorEntry>, encoding: VectorEncoding) -> Batch {
        // Walk backwards to keep the last write, then link in the surviving input order.
        let mut seen = BTreeSet::new();
        let mut updates = Vec::with_capacity(entries.len());
        for entry in entries.into_iter().rev() {
            let encoded = encode_row_key(&entry.of.row);
            if seen.insert(encoded.clone()) {
                updates.push((encoded, VectorUpdate::Upsert(entry)));
            }
        }
        self.link_many(updates.into_iter().rev(), encoding, Batch::new())
    }

    fn remove(&self, row: &RowKey) -> Batch {
        remove_entries(self.view, row)
    }

    fn search(
        &self,
        vector: &[f32],
        space: Id,
        top_k: usize,
        funnel: Option<MrlFunnel>,
        scope: &ScopeValue,
    ) -> Vec<Hit> {
        if top_k == 0 {
            return Vec::new();
        }
        let mut scores = BTreeMap::new();
        vector::score(
            self.view,
            Narrowing::Scope(scope),
            &Default::default(),
            vector,
            space,
            top_k,
            funnel,
            &mut scores,
        );
        finish_hits(scores, BTreeMap::new(), top_k)
    }
}
