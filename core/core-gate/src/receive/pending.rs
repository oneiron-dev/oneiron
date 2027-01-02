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
use core_rows::store::{Batch, BlobHash, LaidIndex, Op, Row, RowIndex, RowKey, Stamp, View, Want};
use core_store::Snapshot;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const PURPOSE_PENDING: Purpose = Purpose::new("gate.receive_pending");

pub(crate) struct RowRun {
    base: Snapshot,
    /// What the units of the run write, by key; `None` for a delete.
    laid: BTreeMap<RowKey, Option<Row>>,
    /// The Store's index of lineage by source, kept for what the run lays too: every arriving row asks which rows
    /// waited on it, and without the index each ask reads the whole table of lineage.
    by_source: LaidIndex,
    /// The markers the run's batch owes: every unit is asked against them.
    owed: BTreeSet<(Name, Vec<u8>)>,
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
            by_source: LaidIndex::new(core_memory::lineage::LINEAGE_BY_SOURCE),
            owed: BTreeSet::new(),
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
        self.base.owes_for(work, key) || self.owed.contains(&(work.clone(), key.to_vec()))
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

    fn set(&mut self, key: &RowKey, row: Option<Row>) {
        self.by_source.file(key, row.as_ref());
        self.laid.insert(key.clone(), row);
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
                    self.set(key, Some(row.clone()));
                }
                Op::Delete { key } => {
                    self.set(key, None);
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
                    self.set(&d.key, Some(row));
                    self.conflicts.insert(d.key.clone());
                }
                Want::Delete(key) => {
                    self.set(key, None);
                    self.conflicts.insert(key.clone());
                }
                Want::Owe { work, key } => {
                    self.owed.insert((work.clone(), key.clone()));
                }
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
        let from = RowKey::new(table.clone(), prefix);
        let own = |k: &RowKey| k.table == *table && k.key.starts_with(prefix);
        for (k, r) in self.laid.range(from..).take_while(|(k, _)| own(k)) {
            match r {
                Some(row) => {
                    merged.insert(k.key.clone(), row.clone());
                }
                None => {
                    merged.remove(&k.key);
                }
            }
        }
        merged.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        self.base.seq()
    }
    fn indexed(&self, index: &RowIndex, under: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        self.by_source.indexed(self, &self.base, index, under)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receive::receive_call;
    use crate::receive::tests::{fixture, me, put_memo, t};
    use core_memory::lineage::{LINEAGE_BY_SOURCE, Lineage, SourceMark, lineage_draft};
    use core_rows::scope::Place;
    use core_rows::store::Draft;

    fn stamp() -> Stamp {
        pending_stamp()
    }

    /// Each key that files a row of the lineage table, as a read of the whole table finds it.
    fn claims_the_scan(view: &dyn View) {
        let rows = view.scan(&LINEAGE_BY_SOURCE.table, b"");
        let filed = |row: &Row| (LINEAGE_BY_SOURCE.keys)(row);
        let mut keys: BTreeSet<Vec<u8>> = rows.iter().flat_map(|(_, row)| filed(row)).collect();
        keys.extend(filed(&lineage("gone", &["old source"]).1));
        for under in keys {
            let mut found = rows.clone();
            found.retain(|(_, row)| filed(row).contains(&under));
            assert_eq!(view.indexed(&LINEAGE_BY_SOURCE, &under), Some(found));
        }
    }

    fn lineage(of: &str, from: &[&str]) -> (RowKey, Row) {
        let key = |name: &str| RowKey::new(core_rows::memory::TABLE_RECORD, name.as_bytes());
        let sources = from.iter().map(|name| (key(name), SourceMark::Unknown));
        let lineage = Lineage {
            written_from: from.iter().map(|name| key(name)).collect(),
            sources: sources.collect(),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };
        let draft = lineage_draft(&key(of), Place::whole_world(stamp().who), &lineage);
        (draft.key, Row::new(draft.kind, draft.place, stamp(), draft.body))
    }

    fn put(of: &str, from: &[&str]) -> Op {
        let (key, row) = lineage(of, from);
        Op::Put { key, row }
    }

    fn draft(of: &str, from: &[&str]) -> Batch {
        let (key, row) = lineage(of, from);
        Batch::new().put(Draft::new(key, row.kind, row.place, row.body))
    }

    /// The run answers the index of lineage for the rows it lays as the Store does for its own, and the markers a
    /// unit's batch owes as the Store does once they are written.
    #[test]
    fn a_run_answers_the_index_and_the_debts_of_what_it_lays() {
        let mut f = fixture(true, core_grant::Reach::Vault);
        let source = put_memo(&mut f.a, &f.o, "source", "alpha", Vec::new(), 40);
        put_memo(&mut f.a, &f.o, "derived", "bravo", vec![source], 41);
        let cx = Receiving { from: me(&f.b), call: receive_call(me(&f.b), t(50)), times: t(50) };
        let mut run = RowRun::start(&f.a, &cx);
        assert!(!run.scan(&LINEAGE_BY_SOURCE.table, b"").is_empty(), "the store holds lineage");
        claims_the_scan(&run);
        run.lay(vec![put("one", &["x", "y"]), put("two", &["x"])], draft("three", &["y"]));
        claims_the_scan(&run);
        // Written again from another source, and taken away.
        let gone = Batch::new().delete(lineage("three", &[]).0);
        run.lay(vec![put("one", &["z"]), Op::Delete { key: lineage("two", &[]).0 }], gone);
        claims_the_scan(&run);
        let rows = run.scan(&LINEAGE_BY_SOURCE.table, b"");
        let stands = |of| rows.iter().any(|(key, _)| *key == lineage(of, &[]).0.key);
        assert!(stands("one") && !stands("two") && !stands("three"));
        let work = core_replica::WORK_INDEX_ARRIVAL;
        assert!(!run.owes(&work, b"k"));
        run.lay(Vec::new(), Batch::new().owe(work.clone(), b"k".to_vec()));
        assert!(run.owes(&work, b"k") && !run.owes(&work, b"other"));
    }
}
