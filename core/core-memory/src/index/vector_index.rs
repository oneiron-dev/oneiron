//! Vector backends return Store changes, not side effects. The caller commits
//! them together with its text/version guard and its marker token.

use super::vector::{self, VectorEntry};
use super::vector_codec::{StoredVector, VectorEncoding, VectorRow};
use super::vector_rows::{SpaceGraph, node_gone};
use super::{Hit, Narrowing, encode_row_key, finish_hits, remove_entries, vector_key};
use core_base::fingerprint::Id;
use core_rows::store::{Batch, RowKey, View};
use core_scope::ScopeValue;
use std::collections::BTreeMap;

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
}

impl VectorIndex for GraphVectorIndex<'_> {
    fn upsert(&self, entry: VectorEntry, encoding: VectorEncoding) -> Batch {
        let encoded = encode_row_key(&entry.of.row);
        let data = StoredVector::encode(&entry.vector, encoding);
        let row = VectorRow::new(entry.of, entry.text, entry.space, data);
        let mut batch = Batch::new().put(row.draft());
        let old = self.view.get(&vector_key(&encoded));
        if let Some(old) = old.as_ref().and_then(VectorRow::read)
            && old.space != row.space
        {
            batch.wants.push(node_gone(&old.space, &encoded));
        }
        // Link by the values the search will see, including any half rounding.
        let mut graph = SpaceGraph::new(self.view, row.space);
        graph.link(&encoded, row.vector.decode(), row.of.place);
        graph.onto(batch)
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
