//! A view with the batches of the earlier parts of one commit laid over it, so that a later part
//! is built on the rows the earlier ones write (the rooting's seal of a project after the fold's
//! views of it). The same rule as G4's private overlay in `fold.rs`: a batch taken in loses its
//! expectations on rows an earlier part wrote, which are about the store before the commit and
//! would never hold. Its rows carry a stamp of no one; nothing outside `open` reads them.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Row, RowKey, Stamp, View, Want};
use std::collections::BTreeMap;

/// The purpose of the id of no one that stamps an overlay's rows.
pub(crate) const PURPOSE_OVERLAY: Purpose = Purpose::new("gate.open_overlay");

pub(crate) struct Overlay<'a> {
    base: &'a dyn View,
    rows: BTreeMap<RowKey, Option<Row>>,
}

impl<'a> Overlay<'a> {
    pub(crate) fn new(base: &'a dyn View) -> Overlay<'a> {
        Overlay { base, rows: BTreeMap::new() }
    }

    /// Lays a part's batch over the view and gives it back without the expectations on rows an
    /// earlier part wrote.
    pub(crate) fn take_in(&mut self, batch: Batch) -> Batch {
        let expects = batch.expects.into_iter().filter(|e| !self.rows.contains_key(&e.key)).collect();
        let nobody = Id::of(PURPOSE_OVERLAY, &[]);
        let stamp = Stamp { who: nobody, when: Moment(0), basis: nobody, machine: nobody };
        for w in &batch.wants {
            match w {
                Want::Put(d) => {
                    let row = Row::new(d.kind.clone(), d.place, stamp, d.body.clone()).with_readers(d.readers.clone());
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

impl View for Overlay<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        match self.rows.get(key) {
            Some(r) => r.clone(),
            None => self.base.get(key),
        }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut merged: BTreeMap<Vec<u8>, Row> = self.base.scan(table, prefix).into_iter().collect();
        for (k, r) in &self.rows {
            if &k.table == table && k.key.starts_with(prefix) {
                match r {
                    Some(row) => {
                        merged.insert(k.key.clone(), row.clone());
                    }
                    None => {
                        merged.remove(&k.key);
                    }
                }
            }
        }
        merged.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        self.base.seq()
    }
}
