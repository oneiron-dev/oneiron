//! A view of the store as it will be once the steps before this one have landed. A way back in
//! is one act whose steps come in a fixed order (step 2, 3.2 item 4); a later step is computed
//! over the rows the earlier ones put, and the Gate joins the steps' batches in that order into
//! one commit. The rows here carry a stand-in stamp: the Gate's stamp is made only at the commit.
//!
//! Since the second pass the live part lays its arriving rows over a view with it too, with the
//! stamps they carry ([`Pending::take_ops`]), to make their index entries in the same commit.

use super::archive::PURPOSE_PENDING_STAMP;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Op, Row, RowKey, Stamp, View, Want};
use std::collections::BTreeMap;

pub(crate) struct Pending<'a> {
    base: &'a dyn View,
    rows: BTreeMap<RowKey, Option<Row>>,
    stamp: Stamp,
}

impl<'a> Pending<'a> {
    pub(crate) fn new(base: &'a dyn View, stamp: Stamp) -> Pending<'a> {
        Pending { base, rows: BTreeMap::new(), stamp }
    }

    /// A pending view whose own puts carry a stand-in for the Gate's stamp of the commit: by
    /// `who` on this machine at `when` (the recording clock handed in).
    pub(crate) fn stand_in(base: &'a dyn View, who: Id, when: Moment) -> Pending<'a> {
        let stamp = Stamp { who, when, basis: Id::of(PURPOSE_PENDING_STAMP, &[&when.0.to_le_bytes()]), machine: who };
        Pending::new(base, stamp)
    }

    /// Drops any pending overlay for `key` so subsequent reads fall back to `base`.
    pub(crate) fn forget(&mut self, key: &RowKey) {
        self.rows.remove(key);
    }

    /// Takes in ops that carry their own stamps (rows that arrived as they were written).
    pub(crate) fn take_ops(&mut self, ops: &[Op]) {
        for op in ops {
            match op {
                Op::Put { key, row } => {
                    self.rows.insert(key.clone(), Some(row.clone()));
                }
                Op::Delete { key } => {
                    self.rows.insert(key.clone(), None);
                }
                _ => {}
            }
        }
    }

    /// Takes in a step's batch, after its expectations on rows an earlier step wrote are dropped:
    /// those are about the store before the act, where such a row did not stand (the Store checks
    /// every expectation of a commit against the moment before it).
    pub(crate) fn take(&mut self, batch: Batch) -> Batch {
        let expects = batch.expects.into_iter().filter(|e| !self.rows.contains_key(&e.key)).collect();
        for w in &batch.wants {
            match w {
                Want::Put(d) => {
                    let row = Row::new(d.kind.clone(), d.place, self.stamp, d.body.clone()).with_readers(d.readers.clone());
                    self.rows.insert(d.key.clone(), Some(row));
                }
                Want::Delete(k) => {
                    self.rows.insert(k.clone(), None);
                }
                Want::Owe { .. } => {}
            }
        }
        Batch { expects, wants: batch.wants, uses: batch.uses }
    }
}

impl View for Pending<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        match self.rows.get(key) {
            Some(r) => r.clone(),
            None => self.base.get(key),
        }
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut out: BTreeMap<Vec<u8>, Row> = self.base.scan(table, prefix).into_iter().collect();
        let start = RowKey { table: table.clone(), key: prefix.to_vec() };
        for (k, r) in self.rows.range(start..).take_while(|(k, _)| &k.table == table && k.key.starts_with(prefix)) {
            match r {
                Some(row) => {
                    out.insert(k.key.clone(), row.clone());
                }
                None => {
                    out.remove(&k.key);
                }
            }
        }
        out.into_iter().collect()
    }

    fn seq(&self) -> u64 {
        self.base.seq()
    }
}
