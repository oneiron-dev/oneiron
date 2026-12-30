//! A view with the batches of the earlier parts of one commit laid over it, so that a later part
//! is built on the rows the earlier ones write (the rooting's seal of a project after the fold's
//! views of it; the short numbers of what a commit puts; a shipped text's branch after its base).
//! The same rule as G4's private overlay in
//! `fold.rs`: a batch taken in loses its expectations on rows an earlier part wrote, which are about
//! the store before the commit and would never hold. The rows of a batch carry a stamp of no one, so
//! no part may expect one of them by its version or keep its stamp.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Op, ReaderRule, Row, RowIndex, RowKey, Stamp, View, Want};
use std::collections::{BTreeMap, BTreeSet};

/// The purpose of the id of no one that stamps an overlay's rows.
pub const PURPOSE_OVERLAY: Purpose = Purpose::new("gate.open_overlay");

type FiledIndexKeys = BTreeSet<(Vec<u8>, Vec<u8>)>;

#[derive(Clone)]
pub struct Overlay<'a> {
    base: &'a dyn View,
    rows: BTreeMap<RowKey, Option<Row>>,
    /// The index kept for the rows laid over the view too ([`Overlay::keeping`]), and what it files: a key of the
    /// index, then the key of a row.
    kept: Option<(RowIndex, FiledIndexKeys)>,
}

impl<'a> Overlay<'a> {
    pub fn new(base: &'a dyn View) -> Overlay<'a> {
        Overlay {
            base,
            rows: BTreeMap::new(),
            kept: None,
        }
    }

    /// The same, with an index of the base kept for the rows laid over it too. Each is filed once, as it comes: a
    /// commit that asks the index for every row it puts does not read all of them again each time.
    pub fn keeping(index: RowIndex, base: &'a dyn View) -> Overlay<'a> {
        let kept = Some((index, BTreeSet::new()));
        Overlay {
            kept,
            ..Overlay::new(base)
        }
    }

    /// Lays one row over the view, or takes it away.
    fn set(&mut self, key: RowKey, row: Option<Row>) {
        if let Some((index, filed)) = &mut self.kept
            && index.table == key.table
        {
            let under = row.as_ref().map(index.keys).unwrap_or_default();
            filed.extend(under.into_iter().map(|under| (under, key.key.clone())));
        }
        self.rows.insert(key, row);
    }

    /// Lays a part's batch over the view and gives it back without the expectations on rows an
    /// earlier part wrote.
    pub fn take_in(&mut self, batch: Batch) -> Batch {
        self.take_in_at(batch, Moment(0))
    }

    /// A document index reads the recording time of each earlier operation as a source mark.
    pub(crate) fn take_in_at(&mut self, batch: Batch, when: Moment) -> Batch {
        let expects = batch
            .expects
            .into_iter()
            .filter(|e| !self.rows.contains_key(&e.key))
            .collect();
        let nobody = Id::of(PURPOSE_OVERLAY, &[]);
        let stamp = Stamp {
            who: nobody,
            when,
            basis: nobody,
            machine: nobody,
        };
        for w in &batch.wants {
            match w {
                Want::Put(d) => {
                    let row = Row::new(d.kind.clone(), d.place, stamp, d.body.clone())
                        .with_readers(d.readers.clone());
                    self.set(d.key.clone(), Some(row));
                }
                Want::Delete(k) => {
                    self.set(k.clone(), None);
                }
                Want::Owe { .. } => {}
            }
        }
        Batch {
            expects,
            wants: batch.wants,
            uses: batch.uses,
        }
    }

    /// Lays the rows over the view that a commit carries beside its batch, under stamps of their own.
    pub fn lay(&mut self, carried: &[Op]) {
        for op in carried {
            match op {
                Op::Put { key, row } => self.set(key.clone(), Some(row.clone())),
                Op::Delete { key } => self.set(key.clone(), None),
                _ => {}
            }
        }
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
        let mut merged: BTreeMap<Vec<u8>, Row> =
            self.base.scan(table, prefix).into_iter().collect();
        let from = RowKey::new(table.clone(), prefix);
        let own = |at: &RowKey| at.table == *table && at.key.starts_with(prefix);
        for (at, row) in self.rows.range(from..).take_while(|(at, _)| own(at)) {
            match row {
                Some(row) => merged.insert(at.key.clone(), row.clone()),
                None => merged.remove(&at.key),
            };
        }
        merged.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        self.base.seq()
    }
    /// The kinds are the base's: a batch declares none.
    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.base.kind_of(kind)
    }
    fn document_admitted(&self, entity: core_rows::memory::EntityId) -> bool {
        let ekey = RowKey::by_id(core_rows::memory::TABLE_ENTITY, entity.0);
        if matches!(self.rows.get(&ekey), Some(None)) {
            return false;
        }
        let staged = StagedRows {
            rows: &self.rows,
            above: None,
        };
        self.base
            .document_admitted_over(&staged, entity)
            .unwrap_or_else(|| {
                if self.rows.get(&ekey).is_some_and(Option::is_some)
                    && self.base.get(&ekey).is_none()
                {
                    true
                } else {
                    self.base.document_admitted(entity)
                }
            })
    }
    fn document_admitted_over(
        &self,
        above: &dyn View,
        entity: core_rows::memory::EntityId,
    ) -> Option<bool> {
        let ekey = RowKey::by_id(core_rows::memory::TABLE_ENTITY, entity.0);
        if above.get(&ekey).is_none() && matches!(self.rows.get(&ekey), Some(None)) {
            return Some(false);
        }
        let combined = StagedRows {
            rows: &self.rows,
            above: Some(above),
        };
        self.base.document_admitted_over(&combined, entity)
    }
    /// Of the one index kept here ([`Overlay::keeping`]): what the base files under the key and what was filed as it was
    /// laid, each row as it stands in this view.
    fn indexed(&self, index: &RowIndex, under: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        let kept = self.kept.as_ref();
        let (_, filed) = kept.filter(|(kept, _)| kept.name == index.name)?;
        let base = self.base.indexed(index, under)?.into_iter();
        let laid = filed.range((under.to_vec(), Vec::new())..);
        let laid = laid.take_while(|(at, _)| at == under);
        let laid = laid.map(|(_, key)| key.clone());
        let keys: BTreeSet<Vec<u8>> = base.map(|(key, _)| key).chain(laid).collect();
        let stands = |key: Vec<u8>| {
            let row = self.get(&RowKey::new(index.table.clone(), key.as_slice()))?;
            (index.keys)(&row).contains(under).then_some((key, row))
        };
        Some(keys.into_iter().filter_map(stands).collect())
    }
}

struct StagedRows<'a> {
    rows: &'a BTreeMap<RowKey, Option<Row>>,
    above: Option<&'a dyn View>,
}

impl View for StagedRows<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if let Some(above) = self.above
            && let Some(row) = above.get(key)
        {
            return Some(row);
        }
        self.rows.get(key).and_then(Option::as_ref).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut merged: BTreeMap<Vec<u8>, Row> = BTreeMap::new();
        let from = RowKey::new(table.clone(), prefix);
        let own = |at: &RowKey| at.table == *table && at.key.starts_with(prefix);
        for (at, row) in self.rows.range(from..).take_while(|(at, _)| own(at)) {
            if let Some(row) = row {
                merged.insert(at.key.clone(), row.clone());
            }
        }
        if let Some(above) = self.above {
            merged.extend(above.scan(table, prefix));
        }
        merged.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::scope::Place;
    use core_rows::store::{Change, Draft};
    use core_store::{Snapshot, Store};
    use proofs_harness::proptest::collection::{btree_map, vec};
    use proofs_harness::proptest::prelude::any;
    use proofs_harness::{Held, claim, hold};
    use std::cell::Cell;

    const T: Name = Name::new("test.rows");

    thread_local!(static FILINGS: Cell<usize> = const { Cell::new(0) });

    /// Files a row under its body, and counts each time it does.
    const BY_BODY: RowIndex = RowIndex {
        name: Name::new("test.by_body"),
        table: T,
        keys: |row| {
            FILINGS.set(FILINGS.get() + 1);
            [row.body.clone()].into()
        },
    };

    fn stamp() -> Stamp {
        let one = Id::of(PURPOSE_OVERLAY, &[b"a test"]);
        Stamp {
            who: one,
            when: Moment(1),
            basis: one,
            machine: one,
        }
    }

    fn put(key: &[u8], body: &[u8]) -> Batch {
        let place = Place::whole_world(stamp().who);
        Batch::new().put(Draft::new(RowKey::new(T, key), T, place, body.to_vec()))
    }

    /// The store as it stands with these rows, and the index kept over them.
    fn stored(rows: Batch) -> Snapshot {
        let (store, mut writer) = Store::open_in_memory();
        writer.keep_index(BY_BODY);
        writer.apply(Change::from_batch(rows, &stamp())).unwrap();
        store.snapshot()
    }

    /// Rows are laid over those of the store, by a batch or beside one: new ones, others in their place, and none
    /// where one was. At each key the index gives the rows that a read of the whole table finds there.
    fn a_kept_index_beside_a_scan() -> Held {
        // What is laid at a key: a body, or nothing (3); and whether it comes in a batch.
        let laid = vec((0..6u8, 0..4u8, any::<bool>()), 0..12);
        let cases = (btree_map(0..6u8, 0..3u8, 1..6), laid);
        hold("an index kept over laid rows", cases, |(stood, laid)| {
            let stood = stood.iter().map(|(key, body)| put(&[*key], &[*body]));
            let before = stored(stood.fold(Batch::new(), Batch::and));
            let mut view = Overlay::keeping(BY_BODY, &before);
            for (key, body, in_a_batch) in laid {
                let batch = match body {
                    3 => Batch::new().delete(RowKey::new(T, [key])),
                    body => put(&[key], &[body]),
                };
                if in_a_batch {
                    view.take_in(batch);
                } else {
                    view.lay(&Change::from_batch(batch, &stamp()).ops);
                }
            }
            for body in 0..3u8 {
                let mut table = view.scan(&T, b"");
                table.retain(|(_, row)| row.body == [body]);
                let filed = view.indexed(&BY_BODY, &[body]);
                claim(filed == Some(table), "the index and the table differ")?;
            }
            Ok(())
        })
    }

    proofs_harness::join!(a_kept_index_gives_what_a_scan_finds: a_kept_index_beside_a_scan());

    /// A commit asks the index about each thing it numbers and then lays the row that names it. No look-up files the
    /// rows laid before it again, or the cost of a commit would grow with the square of its rows.
    #[test]
    fn a_look_up_files_no_laid_row_again() {
        let before = stored(put(b"stood", b"before"));
        let mut view = Overlay::keeping(BY_BODY, &before);
        FILINGS.set(0);
        for n in 0..1_000u16 {
            let body = n.to_be_bytes();
            assert_eq!(view.indexed(&BY_BODY, &body), Some(Vec::new()));
            view.take_in(put(&body, &body));
        }
        assert_eq!(FILINGS.get(), 1_000);
    }
}
