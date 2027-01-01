//! Monitor the work a real verb performs, optionally hiding or moving selected rows.
use super::laboratory::*;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::ScopeValue;
use core_pack_api::rows::store::{ReaderRule, RowIndex};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Get,
    Scan(usize),
    Range,
    Index,
    IndexRange,
}

#[derive(Clone, Debug)]
pub struct Look {
    pub table: Name,
    pub at: Vec<u8>,
    pub access: Access,
}

/// Rows a view gives otherwise than they stand: at another place or, with `None`, not at all.
pub type Changed = Vec<(RowKey, Option<Place>)>;

/// The view a call is given, its changed rows as they are told, with each look at it noted.
struct Watched<'a> {
    view: &'a dyn View,
    looks: Arc<Mutex<Vec<Look>>>,
    changed: Changed,
}

impl Watched<'_> {
    fn look(&self, table: &Name, at: &[u8], access: Access) {
        self.looks.lock().unwrap().push(Look {
            table: table.clone(),
            at: at.to_vec(),
            access,
        });
    }

    fn given(&self, table: &Name, key: &[u8], mut row: Row) -> Option<Row> {
        let mut changed = self.changed.iter();
        if let Some((_, place)) = changed.find(|(at, _)| at.table == *table && at.key == key) {
            row.place = (*place)?;
        }
        Some(row)
    }

    fn rows(&self, table: &Name, rows: Vec<(Vec<u8>, Row)>) -> Vec<(Vec<u8>, Row)> {
        let given = |(key, row): (Vec<u8>, Row)| {
            let row = self.given(table, &key, row)?;
            Some((key, row))
        };
        rows.into_iter().filter_map(given).collect()
    }
}

impl View for Watched<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.look(&key.table, &key.key, Access::Get);
        self.given(&key.table, &key.key, self.view.get(key)?)
    }
    fn get_for_display(&self, key: &RowKey) -> Option<Row> {
        self.look(&key.table, &key.key, Access::Get);
        self.given(&key.table, &key.key, self.view.get_for_display(key)?)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.rows(table, self.view.scan(table, prefix));
        self.look(table, prefix, Access::Scan(rows.len()));
        rows
    }
    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.look(table, from, Access::Range);
        self.rows(table, self.view.scan_range(table, from, to, limit))
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn fault(&self) -> Option<Refusal> {
        self.view.fault()
    }
    fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
        self.view.callers_value(key)
    }
    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.view.kind_of(kind)
    }
    /// What changed rows give is no sum of the vault's.
    fn kept(&self, what: &[u8]) -> Option<Vec<u8>> {
        if !self.changed.is_empty() {
            return None;
        }
        self.view.kept(what)
    }
    fn keep(&self, what: &[u8], sum: &[u8]) {
        if self.changed.is_empty() {
            self.view.keep(what, sum);
        }
    }
    fn kept_from(&self, what: &[u8], tables: &[Name]) -> Option<Vec<u8>> {
        if !self.changed.is_empty() {
            return None;
        }
        self.view.kept_from(what, tables)
    }
    fn keep_from(&self, what: &[u8], tables: &[Name], value: &[u8]) {
        if self.changed.is_empty() {
            self.view.keep_from(what, tables, value);
        }
    }
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        self.look(&index.table, key, Access::Index);
        self.view.indexed(index, key)
    }
    fn indexed_range(
        &self,
        index: &Name,
        lo: &[u8],
        hi: Option<&[u8]>,
        limit: usize,
        newest: bool,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        self.look(index, lo, Access::IndexRange);
        self.view.indexed_range(index, lo, hi, limit, newest)
    }
    fn indexed_entries(
        &self,
        index: &RowIndex,
        from: (&[u8], &[u8]),
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
        self.look(&index.table, from.0, Access::Index);
        self.view.indexed_entries(index, from, to, limit)
    }
}

/// What `ask` is answered, and the looks of its one call of `verb`, which reads the rows as `changed` gives them.
pub fn watched<T>(
    lab: &mut Lab,
    verb: Name,
    changed: Changed,
    ask: impl FnOnce(&mut Lab) -> T,
) -> (T, Vec<Look>) {
    let looks: Arc<Mutex<Vec<Look>>> = Arc::default();
    let noted = looks.clone();
    lab.steps.next(verb, move |call| {
        call.answer_over(&Watched {
            view: call.view,
            looks: noted,
            changed,
        })
    });
    let answer = ask(lab);
    let looks = std::mem::take(&mut *looks.lock().unwrap());
    (answer, looks)
}
