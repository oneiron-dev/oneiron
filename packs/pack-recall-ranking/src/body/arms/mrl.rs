//! A prefix is a distinct embedding space. Ask the ordinary Memory port for
//! that space, then ask it for exact scores over just those rows. Both cosines
//! belong to Memory: this pack decodes neither index entries nor floats.

use super::{Ask, Listed, Reading, Run, passes_status_gate};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::base::{Id, Purpose};
use core_pack_api::rows::memory::Query;
use core_pack_api::rows::store::{Row, RowKey, View};
use std::collections::BTreeSet;

// Memory's public index keys: table, a zero byte, then the row key.
const VECTORS: Name = Name::new("memory.index.vector.entry");
const SPACE: Purpose = Purpose::new("memory.index.space");

/// The transform in core_memory::index::mrl_prefix_space. Neither an unrelated
/// space nor a vector of another full width can take a shortlist slot.
fn prefix_space(space: Option<Id>, dims: usize, fast_dims: usize) -> Id {
    let space = space.unwrap_or_else(|| Id::of(SPACE, &[]));
    let dims = (dims as u64).to_le_bytes();
    let fast_dims = (fast_dims as u64).to_le_bytes();
    Id::of(SPACE, &[b"mrl", &space.to_stored(), &dims, &fast_dims])
}

impl Run<'_> {
    pub(super) fn by_mrl(
        &mut self,
        reading: &Reading,
        vector: Vec<f32>,
        fast_dims: usize,
        shortlist_k: usize,
    ) -> Listed {
        if reading.inside.is_none() {
            return Listed::default();
        }
        let asked = self.asked;
        let prefix = Query {
            vector: Some(vector[..fast_dims].to_vec()),
            vector_space: Some(prefix_space(self.space, vector.len(), fast_dims)),
            inside: asked.counts_inside.to_vec(),
            limit: shortlist_k,
            ..Query::default()
        };
        let shortlist = Shortlist::of(asked, &prefix);
        let mut stopped = shortlist.keys.len() == shortlist_k;
        let full = Query {
            vector: Some(vector),
            vector_space: self.space,
            ..prefix
        };
        let exact = asked.core.memory().plain_search(&shortlist, &full);
        let mut rows = Vec::new();
        for found in exact {
            let (key, row) = (found.hit.row, found.row);
            if reading.admits(asked, &key, &row) && passes_status_gate(&key, &row, &mut self.gated)
            {
                rows.push((key, row, found.hit.score));
            }
        }
        stopped |= rows.len() > reading.limit;
        rows.truncate(reading.limit);
        Listed {
            rows,
            stopped,
            ..Listed::default()
        }
    }
}

/// A further narrowing of the act's own view. The second scan reads only
/// shortlisted vectors by key, and the original view still judges every read.
struct Shortlist<'v> {
    view: &'v dyn View,
    keys: BTreeSet<Vec<u8>>,
}

impl<'v> Shortlist<'v> {
    fn of(asked: &'v Ask, prefix: &Query) -> Self {
        let view = asked.view;
        let found = asked.core.memory().plain_search(view, prefix);
        let keys = found
            .into_iter()
            .map(|one| {
                let row = one.hit.row;
                let table = row.table.as_str().as_bytes();
                [table, &[0], &row.key].concat()
            })
            .collect();
        Self { view, keys }
    }
}

impl View for Shortlist<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if key.table == VECTORS && !self.keys.contains(&key.key) {
            return None;
        }
        self.view.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if *table != VECTORS {
            return self.view.scan(table, prefix);
        }
        let keys = self.keys.iter().filter(|key| key.starts_with(prefix));
        keys.take_while(|_| !self.view.past_deadline())
            .filter_map(|key| {
                let key = RowKey::new(VECTORS, key.clone());
                Some((key.key.clone(), self.view.get(&key)?))
            })
            .collect()
    }

    fn seq(&self) -> u64 {
        self.view.seq()
    }

    fn past_deadline(&self) -> bool {
        self.view.past_deadline()
    }

    fn fault(&self) -> Option<Refusal> {
        self.view.fault()
    }

    fn ahead(&self, keys: &[RowKey]) {
        self.view.ahead(keys);
    }

    fn weighs(&self, begins: bool) -> bool {
        self.view.weighs(begins)
    }

    fn returns(&self, key: &RowKey) {
        self.view.returns(key);
    }
}
