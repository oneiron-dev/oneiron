//! Vector backends return Store changes, not side effects. The caller commits
//! them together with its text/version guard and its marker token.

use super::vector::{self, VectorEntry};
use super::vector_codec::{StoredVector, VectorEncoding, VectorRow, VectorRowRef};
use super::vector_rows::{SpaceGraph, node_gone};
use super::{
    Hit, Narrowing, TABLE_VECTOR, VECTOR_PARTITION_TAG, encode_row_key, finish_hits,
    remove_entries, vector_key, vector_partition_key,
};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::store::{Batch, Draft, Expectation, Expected, Row, RowKey, View, Want};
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

    /// Store an additional embedding. The first space establishes the primary;
    /// subsequent writes to a different space change only its directory entry.
    pub fn upsert_space(&self, entry: VectorEntry, encoding: VectorEncoding) -> Batch {
        self.one(VectorUpdate::Add(entry), encoding)
    }

    pub(super) fn one(&self, update: VectorUpdate, encoding: VectorEncoding) -> Batch {
        let of = match &update {
            VectorUpdate::Upsert(entry) | VectorUpdate::Add(entry) => &entry.of,
            VectorUpdate::Relink(row) => &row.of,
        };
        let encoded = encode_row_key(&of.row);
        self.link_many([(encoded, update)], encoding, Batch::new())
    }

    fn prepare(
        &self,
        encoded: &[u8],
        entry: VectorEntry,
        encoding: VectorEncoding,
        additive: bool,
        batch: &mut Batch,
    ) -> (VectorRow, Option<Id>) {
        let data = StoredVector::encode(&entry.vector, encoding);
        let mut row = VectorRow::new(entry.of, entry.text, entry.space, data);
        let key = vector_key(encoded);
        let held = self.view.get(&key);
        // Two fills of different spaces need not touch a common graph node.
        // Serialize the directory itself, including the first write.
        let is = held
            .as_ref()
            .map_or(Expected::Absent, |r| Expected::Version(r.version()));
        batch.expects.push(Expectation { key, is });
        let mut left = None;
        if let Some(mut old) = held.as_ref().and_then(VectorRow::read) {
            let moved = |space, place| Want::Delete(vector_partition_key(&space, &place, encoded));
            if let Some(place) = old.extras.remove(&row.space)
                && place != row.of.place
            {
                batch.wants.push(moved(row.space, place));
            }
            if additive && old.space != row.space {
                old.extras.insert(row.space, row.of.place);
                batch.wants.push(Want::Put(old.primary(encoded)));
                batch.wants.push(Want::Put(row.partition(encoded)));
                return (row, None);
            }
            if old.space != row.space || old.of.place != row.of.place {
                batch.wants.push(moved(old.space, old.of.place));
            }
            left = (old.space != row.space).then_some(old.space);
            row.extras = old.extras;
        }
        row.write_primary(encoded, batch);
        (row, left)
    }

    /// Each key occurs once. A held row joins the same graph as a new vector
    /// without rewriting its primary or changing its encoding.
    pub(super) fn link_many(
        &self,
        updates: impl IntoIterator<Item = (Vec<u8>, VectorUpdate)>,
        encoding: VectorEncoding,
        mut batch: Batch,
    ) -> Batch {
        let mut links = BTreeMap::<Id, Vec<(Vec<u8>, VectorRow)>>::new();
        let mut departures = BTreeMap::<Id, Vec<Vec<u8>>>::new();
        for (encoded, update) in updates {
            let additive = matches!(update, VectorUpdate::Add(_));
            let row = match update {
                VectorUpdate::Upsert(entry) | VectorUpdate::Add(entry) => {
                    let (row, left) = self.prepare(&encoded, entry, encoding, additive, &mut batch);
                    if let Some(space) = left {
                        batch.wants.push(node_gone(&space, &encoded));
                        departures.entry(space).or_default().push(encoded.clone());
                    }
                    row
                }
                VectorUpdate::Relink(row) => {
                    let key = vector_partition_key(&row.space, &row.of.place, &encoded);
                    if self.view.get(&key).is_none() {
                        let owner = vector_key(&encoded);
                        if let Some(held) = self.view.get(&owner) {
                            batch = batch.expect(owner, Expected::Version(held.version()));
                        }
                        batch = batch.put(row.partition(&encoded));
                    }
                    row
                }
            };
            links.entry(row.space).or_default().push((encoded, row));
        }
        if !links.is_empty() && !vector::has_partition(self.view, &[VECTOR_PARTITION_TAG]) {
            self.partition_legacy(&mut batch);
        }
        for (space, rows) in links {
            let view = GraphView::new(self.view, space);
            let mut graph = SpaceGraph::new(&view, space);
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

    /// The first partition switches searches off the legacy range. Copy the
    /// remaining legacy vectors in that same commit, not on every query.
    fn partition_legacy(&self, batch: &mut Batch) {
        partition_legacy_into(self.view, batch, None, true);
    }
}

/// Copy the legacy range without overwriting partitions written or removed in
/// this batch. A replica carries its own partition outside the batch and must
/// not depend on the versions of unrelated local primaries.
pub(super) fn partition_legacy_into(
    view: &dyn View,
    batch: &mut Batch,
    skip_partition_key: Option<&[u8]>,
    add_expects: bool,
) {
    let legacy = view.scan(&TABLE_VECTOR, &[]);
    if legacy.is_empty() {
        return;
    }
    let changed: BTreeSet<_> = batch
        .wants
        .iter()
        .filter_map(|want| match want {
            Want::Put(d) => Some(d.key.clone()),
            Want::Delete(key) => Some(key.clone()),
            Want::Owe { .. } => None,
        })
        .collect();
    for (encoded, row) in legacy {
        let Some(old) = VectorRowRef::parse(&row.body) else {
            continue;
        };
        let key = vector_partition_key(&old.space, &old.of.place, &encoded);
        if skip_partition_key == Some(key.key.as_slice())
            || changed.contains(&key)
            || encode_row_key(&old.of.row) != encoded
        {
            continue;
        }
        let primary = vector_key(&encoded);
        if add_expects && !changed.contains(&primary) {
            batch.expects.push(Expectation {
                key: primary,
                is: Expected::Version(row.version()),
            });
        }
        let draft = Draft::new(key, TABLE_VECTOR, row.place, row.body).with_readers(row.readers);
        batch.wants.push(Want::Put(draft));
    }
}

pub(super) enum VectorUpdate {
    Upsert(VectorEntry),
    Add(VectorEntry),
    Relink(VectorRow),
}

/// SpaceGraph asks for a vector by owner key. Resolve that point read through
/// the primary's directory, without changing how it reads neighbour lists.
pub(super) struct GraphView<'a> {
    view: &'a dyn View,
    space: Id,
}

impl<'a> GraphView<'a> {
    pub(super) fn new(view: &'a dyn View, space: Id) -> Self {
        Self { view, space }
    }
}

impl View for GraphView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.view.get(key)?;
        if key.table != TABLE_VECTOR || !VectorRowRef::has_directory(&row.body) {
            return Some(row);
        }
        let primary = VectorRowRef::parse(&row.body)?;
        if primary.space == self.space {
            return Some(row);
        }
        let place = *primary.extras()?.get(&self.space)?;
        let partition = vector_partition_key(&self.space, &place, &key.key);
        self.view.get(&partition)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.view.scan(table, prefix)
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.view.scan_range(table, from, to, limit)
    }

    fn past_deadline(&self) -> bool {
        self.view.past_deadline()
    }

    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

impl VectorIndex for GraphVectorIndex<'_> {
    fn upsert(&self, entry: VectorEntry, encoding: VectorEncoding) -> Batch {
        self.one(VectorUpdate::Upsert(entry), encoding)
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
