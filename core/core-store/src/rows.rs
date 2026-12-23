//! The rows of one moment: each kept as it is with the commit that put it, but for the rows of the word index, which
//! [`crate::word_rows::Words`] keeps packed and gives back byte for byte when they are read. A reader asks here and
//! cannot tell the two apart.

use crate::kinds::KindDecl;
use crate::shared::TableMap;
use crate::word_rows::{Taken, Words, is_word_table};
use crate::{Row, RowKey};
use core_base::register::Name;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

type Kinds = BTreeMap<Name, KindDecl>;

/// A row with the commit that last put it ([`core_rows::store::WholeView::written_at`]).
#[derive(Clone)]
pub(crate) struct Kept {
    pub row: Row,
    pub seq: u64,
}

#[derive(Clone, Default)]
pub(crate) struct Rows {
    kept: TableMap<Kept>,
    pub words: Words,
}

impl Rows {
    /// The row at `key`.
    pub fn get(&self, key: &RowKey) -> Option<Cow<'_, Row>> {
        match self.kept.get(key) {
            Some(kept) => Some(Cow::Borrowed(&kept.row)),
            None if is_word_table(&key.table) => self.words.get(key).map(|(row, _)| Cow::Owned(row)),
            None => None,
        }
    }

    pub fn contains(&self, key: &RowKey) -> bool {
        self.kept.contains_key(key) || (is_word_table(&key.table) && self.words.get(key).is_some())
    }

    /// The commit that last put the row at `key`.
    pub fn written_at(&self, key: &RowKey) -> Option<u64> {
        match self.kept.get(key) {
            Some(kept) => Some(kept.seq),
            None if is_word_table(&key.table) => self.words.get(key).map(|(_, seq)| seq),
            None => None,
        }
    }

    /// Puts `row` at `key` in commit `seq`; the words and their counts follow in the same step.
    pub fn put(&mut self, kinds: Option<&Kinds>, key: &RowKey, row: Row, seq: u64) {
        if is_word_table(&key.table) {
            match self.words.put(&mut self.kept, kinds, key, &row, seq) {
                Taken::Packed => {
                    self.kept.remove(key);
                }
                Taken::Keep => {
                    self.kept.insert(key.clone(), Kept { row, seq });
                }
            }
            return;
        }
        let new = row.clone();
        let old = self.kept.insert(key.clone(), Kept { row, seq }).map(|kept| kept.row);
        self.words.row_changed(&self.kept, kinds, key, old.as_ref(), Some(&new));
    }

    /// Takes the row at `key` out.
    pub fn remove(&mut self, kinds: Option<&Kinds>, key: &RowKey) {
        if is_word_table(&key.table) {
            let kept = self.kept.get(key).map(|kept| kept.row.clone());
            self.words.remove(&mut self.kept, kinds, key, kept.as_ref());
            self.kept.remove(key);
        } else if self.kept.contains_key(key)
            && let Some(old) = self.kept.remove(key)
        {
            self.words.row_changed(&self.kept, kinds, key, Some(&old.row), None);
        }
    }

    /// The table of kinds goes from `was` to `now`.
    pub fn kinds_replaced(&mut self, was: Option<&Kinds>, now: &Kinds) {
        self.words.kinds_replaced(&self.kept, was, now);
    }

    /// The rows of `table` whose key begins with `prefix` and that `within` takes, in key order; `most` of them.
    pub fn scan(&self, table: &Name, prefix: &[u8], within: &dyn Fn(&[u8]) -> bool, admits: &dyn Fn(&Row) -> bool, most: usize) -> Vec<(Vec<u8>, Row)> {
        let start = RowKey { table: table.clone(), key: prefix.to_vec() };
        let of_table = self.kept.range_from(&start).take_while(|(k, _)| k.table == *table && k.key.starts_with(prefix));
        let kept = of_table.filter(|(k, _)| within(&k.key)).filter(|(_, kept)| admits(&kept.row)).take(most).map(|(k, kept)| (k.key.clone(), kept.row.clone()));
        if !is_word_table(table) || self.words.rows() == 0 {
            return kept.collect();
        }
        let mut all: BTreeMap<Vec<u8>, Row> = self.words.scan(table, prefix, within).into_iter().filter(|(_, row)| admits(row)).collect();
        all.extend(kept);
        all.into_iter().take(most).collect()
    }

    /// The rows of `table` from the key `from` on that stay under `to`, in key order; `most` of them.
    pub fn range(&self, table: &Name, from: &[u8], to: Option<&[u8]>, admits: &dyn Fn(&Row) -> bool, most: usize) -> Vec<(Vec<u8>, Row)> {
        let under = |key: &[u8]| to.is_none_or(|to| key < to);
        let start = RowKey { table: table.clone(), key: from.to_vec() };
        let of_table = self.kept.range_from(&start).take_while(|(k, _)| k.table == *table && under(&k.key));
        let kept = of_table.filter(|(_, kept)| admits(&kept.row)).take(most).map(|(k, kept)| (k.key.clone(), kept.row.clone()));
        if !is_word_table(table) || self.words.rows() == 0 {
            return kept.collect();
        }
        let shared = to.map_or(0, |to| from.iter().zip(to).take_while(|(a, b)| a == b).count());
        let within = |key: &[u8]| key >= from && under(key);
        let mut all: BTreeMap<Vec<u8>, Row> = self.words.scan(table, &from[..shared], &within).into_iter().filter(|(_, row)| admits(row)).collect();
        all.extend(kept);
        all.into_iter().take(most).collect()
    }

    /// The rows kept as they are: every row but those the words stand for.
    pub fn kept(&self) -> &TableMap<Kept> {
        &self.kept
    }

    /// Every row the words stand for, made, in key order.
    pub fn of_words(&self) -> Vec<(RowKey, Row)> {
        let mut out = Vec::with_capacity(self.words.rows());
        for table in [core_rows::words::TABLE_LIST, core_rows::words::TABLE_DOCUMENT, core_rows::words::TABLE_POSTING] {
            let rows = self.words.scan(&table, &[], &|_| true).into_iter();
            out.extend(rows.map(|(key, row)| (RowKey::new(table.clone(), key), row)));
        }
        out
    }

    /// Takes in one row of an image. Its commit comes after ([`Rows::commit_of`]); nothing is counted until
    /// [`Rows::settle`].
    pub fn take_in(&mut self, key: RowKey, row: Row) {
        if is_word_table(&key.table) && self.words.take_in(&key, &row) {
            return;
        }
        self.kept.insert(key, Kept { row, seq: 0 });
    }

    /// The commit that last put the row at `key` of an image.
    pub fn commit_of(&mut self, key: &RowKey, seq: u64) {
        if let Some(kept) = self.kept.get_mut(key) {
            kept.seq = seq;
        } else if is_word_table(&key.table) {
            self.words.commit_of(key, seq);
        }
    }

    /// The rows of an image are all in: the words are counted now, each once, by the rows as they stand. Called before
    /// the first record after the image is applied.
    pub fn settle(&mut self, kinds: Option<&Kinds>) {
        self.words.settle(&self.kept, kinds);
    }

    /// The image and the journal are in: the words of a vault of before, a row a posting, are packed.
    pub fn pack_lists(&mut self, kinds: Option<&Kinds>) -> bool {
        self.words.pack_lists(&mut self.kept, kinds)
    }
}

/// The rows of the words as a snapshot lends them: made at the first ask.
pub(crate) type Made = std::sync::OnceLock<Arc<Vec<(RowKey, Row)>>>;
