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
use core_memory::lineage::LINEAGE_BY_SOURCE;
use core_rows::store::{Batch, LaidIndex, Op, Row, RowIndex, RowKey, Stamp, View, Want};
use std::collections::BTreeMap;

pub(crate) struct Pending<'a> {
    base: &'a dyn View,
    rows: BTreeMap<RowKey, Option<Row>>,
    /// The base's index of lineage by source, kept for the rows laid here too: the index entries of an arriving row
    /// ask it for the rows that waited on it.
    by_source: LaidIndex,
    stamp: Stamp,
}

impl<'a> Pending<'a> {
    pub(crate) fn new(base: &'a dyn View, stamp: Stamp) -> Pending<'a> {
        Pending { base, rows: BTreeMap::new(), by_source: LaidIndex::new(LINEAGE_BY_SOURCE), stamp }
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

    fn set(&mut self, key: RowKey, row: Option<Row>) {
        self.by_source.file(&key, row.as_ref());
        self.rows.insert(key, row);
    }

    /// Takes in ops that carry their own stamps (rows that arrived as they were written).
    pub(crate) fn take_ops(&mut self, ops: &[Op]) {
        for op in ops {
            match op {
                Op::Put { key, row } => {
                    self.set(key.clone(), Some(row.clone()));
                }
                Op::Delete { key } => {
                    self.set(key.clone(), None);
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
                    self.set(d.key.clone(), Some(row));
                }
                Want::Delete(k) => {
                    self.set(k.clone(), None);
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

    fn indexed(&self, index: &RowIndex, under: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        self.by_source.indexed(self, self.base, index, under)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_memory::lineage::{Lineage, SourceMark, lineage_draft};
    use core_rows::scope::Place;
    use core_rows::store::{Change, Draft};
    use std::collections::BTreeSet;

    fn stamp() -> Stamp {
        let one = Id::of(crate::PURPOSE_WANTS_MARK, &[b"a test"]);
        Stamp { who: one, when: Moment(1), basis: one, machine: one }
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

    #[test]
    fn the_index_of_lineage_holds_for_the_rows_laid_over_it() {
        let (store, mut writer) = core_store::Store::open_in_memory();
        writer.keep_index(LINEAGE_BY_SOURCE);
        let stood = draft("one", &["x", "old source"]).and(draft("two", &["x"]));
        writer.apply(Change::from_batch(stood, &stamp())).unwrap();
        let before = store.snapshot();
        let mut pending = Pending::stand_in(&before, stamp().who, Moment(2));
        claims_the_scan(&pending);
        pending.take_ops(&[put("one", &["y"]), put("three", &["x", "y"])]);
        claims_the_scan(&pending);
        pending.take(draft("four", &["y"]).delete(lineage("two", &[]).0));
        claims_the_scan(&pending);
        pending.take_ops(&[Op::Delete { key: lineage("three", &[]).0 }]);
        claims_the_scan(&pending);
        assert_eq!(pending.scan(&LINEAGE_BY_SOURCE.table, b"").len(), 2);
    }
}
