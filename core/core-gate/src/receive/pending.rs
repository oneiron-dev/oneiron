//! One run of arriving units that share a commit: the raw snapshot the run started from, with
//! what the units taken so far will write laid over it, so that Replica judges each unit on the
//! state the ones before it leave (as the fold's own overlay does for a run of acts).
//!
//! The commit door applies a plan's arriving ops before its stamped batch. So a run must never
//! hold a unit that carries a row onto a key an earlier unit's BATCH writes ([`RowRun::conflicts`]):
//! the earlier write would land after the later one. Every other order is kept: arriving ops among
//! themselves in unit order, batches among themselves in unit order, and an arriving row before a
//! later unit's batch.

use super::handed::HandedValues;
use super::model_ids::Judged;
use super::Receiving;
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_replica::{Taken, Then, Unit};
use core_rows::scope::Moment;
use core_rows::store::{Batch, BlobHash, Op, Row, RowKey, Stamp, View, Want};
use core_store::Snapshot;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const PURPOSE_PENDING: Purpose = Purpose::new("gate.receive_pending");

pub(crate) struct RowRun {
    base: Snapshot,
    /// What the units of the run write, by key; `None` for a delete.
    laid: BTreeMap<RowKey, Option<Row>>,
    /// Keys written by the stamped batch or with a blob binding changed by this run.
    conflicts: BTreeSet<RowKey>,
    pub(crate) carried: Vec<Op>,
    pub(crate) batch: Batch,
    pub(crate) thens: Vec<Then>,
    pub(crate) units: Vec<Unit>,
    pub(crate) handed: HandedValues,
    /// The large bytes staged for the run's commit, to take back if it does not land.
    pub(crate) staged: Vec<BlobHash>,
    /// What the run has judged of the receipts that prove the short numbers.
    pub(super) judged: Judged,
}

impl RowRun {
    /// A run over the store as it is now, with the values handed down fetched from the folded
    /// state as it is now (an act run before it may have changed who is in and who carries what).
    pub(crate) fn start(gate: &Gate, cx: &Receiving) -> RowRun {
        let base = gate.store.snapshot();
        let handed = HandedValues::of(gate, &base, cx.from, cx.times);
        RowRun {
            base,
            laid: BTreeMap::new(),
            conflicts: BTreeSet::new(),
            carried: Vec::new(),
            batch: Batch::new(),
            thens: Vec::new(),
            units: Vec::new(),
            handed,
            staged: Vec::new(),
            judged: Judged::default(),
        }
    }

    /// Read marker debt over the same moment as the rows, including an erase taken
    /// earlier in this run. The run can owe markers but cannot clear them.
    pub(super) fn owes(&self, work: &Name, key: &[u8]) -> bool {
        self.base.owes_for(work, key)
            || self.batch.wants.iter().any(|want| {
                matches!(want, Want::Owe { work: w, key: k } if w == work && k == key)
            })
    }

    /// The large bytes the row at `key` uses on this machine, by the snapshot the run is judged on.
    pub(crate) fn used_here(&self, key: &RowKey) -> Vec<BlobHash> {
        self.base.blobs_of_row(key)
    }

    /// True when the unit would carry a row onto a key an earlier unit's batch writes. A step that binds or ends
    /// large bytes is a write of its row's key (an answer may be only such steps, for a row held as it arrived).
    /// And a write of a key an earlier unit of the run bound bytes to: the Store's list it was judged on is stale.
    pub(crate) fn conflicts(&self, taken: &Taken) -> bool {
        taken.carried.iter().any(|op| match op {
            Op::Put { key, .. } | Op::Delete { key } | Op::UseBlobFor { key, .. }
            | Op::DropBlobFor { key, .. } => self.conflicts.contains(key),
            _ => false,
        })
    }

    /// Lays one unit's arriving ops and batch over the run. Its expectations on keys an earlier
    /// unit of the run writes are dropped: they were read from this overlay, and the Store checks
    /// every expectation against the store before the commit (the Gate is the one writer, GA-6
    /// holds for the run as a whole through the expectations of the first unit on each key).
    pub(crate) fn lay(&mut self, carried: Vec<Op>, batch: Batch) {
        let expects = batch.expects.into_iter().filter(|e| !self.laid.contains_key(&e.key)).collect();
        for op in &carried {
            match op {
                Op::Put { key, row } => {
                    self.laid.insert(key.clone(), Some(row.clone()));
                }
                Op::Delete { key } => {
                    self.laid.insert(key.clone(), None);
                }
                Op::UseBlobFor { key, .. } | Op::DropBlobFor { key, .. } => {
                    self.conflicts.insert(key.clone());
                }
                _ => {}
            }
        }
        for want in &batch.wants {
            match want {
                Want::Put(d) => {
                    // The commit's stamp is not known before the commit: a row the batch writes is
                    // laid with a stamp of no one at moment 0, so any arriving row merged with it
                    // wins and is caught by `conflicts`, and is judged again on the true row.
                    let row = Row::new(d.kind.clone(), d.place, pending_stamp(), d.body.clone()).with_readers(d.readers.clone());
                    self.laid.insert(d.key.clone(), Some(row));
                    self.conflicts.insert(d.key.clone());
                }
                Want::Delete(key) => {
                    self.laid.insert(key.clone(), None);
                    self.conflicts.insert(key.clone());
                }
                Want::Owe { .. } => {}
            }
        }
        self.carried.extend(carried);
        self.batch = std::mem::take(&mut self.batch).and(Batch { expects, wants: batch.wants, uses: batch.uses });
    }
}

fn pending_stamp() -> Stamp {
    let nobody = Id::of(PURPOSE_PENDING, &[]);
    Stamp { who: nobody, when: Moment(0), basis: nobody, machine: nobody }
}

impl View for RowRun {
    fn get(&self, key: &RowKey) -> Option<Row> {
        match self.laid.get(key) {
            Some(r) => r.clone(),
            None => self.base.get(key),
        }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut merged: BTreeMap<Vec<u8>, Row> = self.base.scan(table, prefix).into_iter().collect();
        for (k, r) in &self.laid {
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
