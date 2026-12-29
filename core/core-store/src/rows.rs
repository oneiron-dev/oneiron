//! The rows of one moment: each kept as it is with the commit that put it, but for the rows of the word index, which
//! [`crate::word_rows::Words`] keeps packed and gives back byte for byte when they are read. A reader asks here and
//! cannot tell the two apart.
//!
//! On the journal the rows kept as they are lie in three layers ([`crate::state::over`]): the newest in memory, those a
//! compaction is writing, and the files of pages. [`KeptRows`] reads through all three; with nothing below it is the
//! one map it always was.

use crate::kinds::KindDecl;
use crate::pages::file::{BodyAt, Entry, Held, PageFile, Passed, Slot, Unread};
use crate::pages::merge::{Merge, Run};
use crate::pages::stand::Begin;
use crate::pages::{PART_ROWS, PART_WORD_GUARD, PART_WORD_KINDS};
use crate::shared::{SharedMap, TableMap};
use crate::state::over::{Over, Under, row_slot};
use crate::word_rows::{Sides, Taken, Words, is_word_table};
use crate::{Row, RowKey};
use core_base::register::Name;
use core_rows::scope::Place;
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

/// The rows kept as rows: the newest in memory, over what lies below them.
#[derive(Clone, Default)]
pub(crate) struct KeptRows {
    now: TableMap<Kept>,
    /// The rows taken out that a layer below may still hold, each with the commit that took it.
    gone: SharedMap<RowKey, u64>,
    under: Option<Arc<Under>>,
    /// The commit being applied: what a row taken out is marked gone with.
    at: u64,
}

fn key_of(slot: &Slot) -> RowKey {
    RowKey {
        table: slot.table.clone(),
        key: slot.key.clone(),
    }
}

impl KeptRows {
    fn below(&self) -> Option<&Under> {
        self.under
            .as_deref()
            .filter(|under| !under.all_here(PART_ROWS))
    }

    /// The newest rows, in memory: every kept row, when nothing lies below.
    pub fn here(&self) -> &TableMap<Kept> {
        &self.now
    }

    pub fn get(&self, key: &RowKey) -> Option<Cow<'_, Kept>> {
        if let Some(kept) = self.now.get(key) {
            return Some(Cow::Borrowed(kept));
        }
        let under = self.below()?;
        if self.gone.contains_key(key) {
            return None;
        }
        under.row(key).map(Cow::Owned)
    }

    pub fn contains_key(&self, key: &RowKey) -> bool {
        self.now.contains_key(key) || self.get(key).is_some()
    }

    fn not_gone(&mut self, key: &RowKey) {
        if self.gone.len() > 0 && self.gone.contains_key(key) {
            self.gone.remove(key);
        }
    }

    pub fn insert(&mut self, key: RowKey, kept: Kept) {
        self.not_gone(&key);
        self.now.insert(key, kept);
    }

    /// Puts `kept` at `key` and gives the place and kind of the row that stood there.
    fn replace(&mut self, key: RowKey, kept: Kept) -> Option<(Place, Name)> {
        let below = match self.below() {
            Some(under) if !self.now.contains_key(&key) && !self.gone.contains_key(&key) => {
                under.row(&key)
            }
            _ => None,
        };
        self.not_gone(&key);
        self.now.insert(key, kept)
            .map(|old| {
                let row = &old.value().row;
                (row.place, row.kind.clone())
            })
            .or_else(|| below.map(|old| (old.row.place, old.row.kind)))
    }

    /// Marks the row at `key` gone where a layer below may hold it.
    fn hide(&mut self, key: &RowKey) {
        if self.below().is_some_and(|under| under.may_hold_row(key)) && !self.gone.contains_key(key)
        {
            self.gone.insert(key.clone(), self.at);
        }
    }

    /// Takes the row at `key` out and gives it.
    pub fn remove(&mut self, key: &RowKey) -> Option<Kept> {
        let here = if self.now.contains_key(key) {
            self.now.remove(key)
        } else {
            None
        };
        let below = match self.below() {
            Some(under) if here.is_none() && !self.gone.contains_key(key) => under.row(key),
            _ => None,
        };
        self.hide(key);
        here.or(below)
    }

    /// Takes the row at `key` out, when one is there; what it was is not read.
    pub fn drop_key(&mut self, key: &RowKey) {
        if self.now.contains_key(key) {
            self.now.remove(key);
        }
        self.hide(key);
    }

    /// The kept rows from `start` on (from the first, with `None`), in key order, each owned by whoever takes it. A
    /// pass over the whole vault (`passing`) reads the files ahead and counts as no use of a page.
    pub fn from<'a>(
        &'a self,
        start: Option<&'a RowKey>,
        passing: bool,
    ) -> Box<dyn Iterator<Item = (RowKey, Kept)> + 'a> {
        let Some(under) = self.below() else {
            return Box::new(
                from_in(&self.now, start).map(|(key, kept)| (key.clone(), kept.clone())),
            );
        };
        let from = start.map(row_slot);
        let begin = from.as_ref().map_or(Begin::Part(PART_ROWS), Begin::At);
        let files = under.stand.runs(PART_ROWS, begin, passing);
        let all = under.fault.ending(self.over(under, files, start));
        Box::new(
            all.take_while(|(slot, _)| slot.part == PART_ROWS)
                .filter_map(move |(slot, entry)| {
                    let kept = match passing {
                        true => under.kept_in_a_pass(&slot, entry)?,
                        false => under.kept_of(&slot, entry)?,
                    };
                    Some((key_of(&slot), kept))
                }),
        )
    }

    /// The kept rows after `after` (from the first, with `None`) as whoever moves texts walks them, `most` at the
    /// most: each without its body, with the bytes of that body and, where it left its page, what the page names
    /// of it. No body that left its page is opened, and the walk counts as no use of a page.
    pub fn light(
        &self,
        after: Option<&RowKey>,
        most: usize,
    ) -> Vec<(RowKey, Kept, u64, Option<BodyAt>)> {
        let light = |key: RowKey, mut row: Row, seq: u64, away: Option<BodyAt>| {
            let bytes = away.map_or(row.body.len() as u64, |at| at.bytes);
            row.body = Vec::new();
            (key, Kept { row, seq }, bytes, away)
        };
        let not_first = |key: &RowKey| Some(key) != after;
        let Some(under) = self.below() else {
            let here = from_in(&self.now, after).filter(|(key, _)| not_first(key));
            return here
                .take(most)
                .map(|(key, kept)| light(key.clone(), kept.row.clone(), kept.seq, None))
                .collect();
        };
        let from = after.map(row_slot);
        let begin = from.as_ref().map_or(Begin::Part(PART_ROWS), Begin::At);
        let files = under.stand.runs(PART_ROWS, begin, true);
        let all = under.fault.ending(self.over(under, files, after));
        all.take_while(|(slot, _)| slot.part == PART_ROWS)
            .filter_map(|(slot, entry)| {
                let left = entry.held.left(&slot);
                match (entry.held, left) {
                    (Held::Row(row), _) => Some(light(key_of(&slot), row, entry.seq, None)),
                    (_, Some((row, at))) => Some(light(key_of(&slot), row, entry.seq, Some(at))),
                    _ => None,
                }
            })
            .filter(|(key, ..)| not_first(key))
            .take(most)
            .collect()
    }

    /// The rows at `keys` are about to be read: what of them lies in the files is asked of the disk together.
    pub fn ahead(&self, keys: &[RowKey]) {
        let Some(under) = self.below() else {
            return;
        };
        let below: Vec<RowKey> = keys
            .iter()
            .filter(|key| !self.now.contains_key(key) && !self.gone.contains_key(key))
            .cloned()
            .collect();
        under.ahead(&below);
    }

    /// How the row at `key` lies in the files below the newest changes, when it is the row of the moment: its
    /// entry as its page holds it (without a body that left) and the commit of it.
    pub fn lying(&self, key: &RowKey) -> Option<(u64, Option<BodyAt>, u64)> {
        if self.now.contains_key(key) || self.gone.contains_key(key) {
            return None;
        }
        let under = self.below()?;
        if under.written.as_ref().is_some_and(|written| {
            written.rows.contains_key(key) || written.rows_gone.contains_key(key)
        }) {
            return None;
        }
        let slot = row_slot(key);
        let entry = under.in_files(&slot)?;
        let left = entry.held.left(&slot);
        match (entry.held, left) {
            (Held::Row(row), _) => Some((entry.seq, None, row.body.len() as u64)),
            (_, Some((_, at))) => Some((entry.seq, Some(at), at.bytes)),
            _ => None,
        }
    }

    /// Every kept row in key order, through every layer, for a pass that goes on past what a file of pages cannot
    /// give: `passed` is told of each such stretch ([`PageFile::past`]), and this moment notes nothing as unread for
    /// it. What the pass gives of a table that a stretch touches may be an older version, or lack rows.
    pub fn past<'a>(
        &'a self,
        passed: &'a Passed<'a>,
    ) -> Box<dyn Iterator<Item = Result<(RowKey, Kept), Unread>> + 'a> {
        let Some(under) = self.below() else {
            let here = from_in(&self.now, None);
            return Box::new(here.map(|(key, kept)| Ok((key.clone(), kept.clone()))));
        };
        let all = self.over(under, under.stand.runs_past(PART_ROWS, passed), None);
        Box::new(all.filter_map(move |next| {
            let whole = next.and_then(|(slot, entry)| {
                let entry = under.stand.whole_in_a_pass(&slot, entry)?;
                Ok((slot, entry))
            });
            whole.map(row_of).transpose()
        }))
    }

    /// The three layers as one run of slots from `start` on, each slot once, what is gone left out: `files` are the
    /// runs of the files under the maps, newest first.
    fn over<'a>(
        &'a self,
        under: &'a Under,
        files: Vec<Run<'a>>,
        start: Option<&'a RowKey>,
    ) -> Run<'a> {
        let slots = |map: &'a TableMap<Kept>| {
            from_in(map, start).map(|(key, kept)| {
                (
                    row_slot(key),
                    Entry {
                        seq: kept.seq,
                        held: Held::Row(kept.row.clone()),
                    },
                )
            })
        };
        let mut below: Run<'a> = Box::new(Merge::new(files, false));
        if let Some(written) = &under.written {
            let hidden = |slot: &Slot| {
                written.rows_gone.len() > 0 && written.rows_gone.contains_key(&key_of(slot))
            };
            below = Over::run(slots(&written.rows), below, hidden);
        }
        let hidden = |slot: &Slot| self.gone.len() > 0 && self.gone.contains_key(&key_of(slot));
        Over::run(slots(&self.now), below, hidden)
    }
}

/// The rows of one map from `start` on (from the first, with `None`), in key order.
fn from_in<'a>(
    map: &'a TableMap<Kept>,
    start: Option<&'a RowKey>,
) -> Box<dyn Iterator<Item = (&'a RowKey, &'a Kept)> + 'a> {
    match start {
        Some(start) => Box::new(map.range_from(start)),
        None => Box::new(map.iter()),
    }
}

/// The row an entry of a run holds, with its commit.
fn row_of((slot, entry): (Slot, Entry)) -> Option<(RowKey, Kept)> {
    let Held::Row(row) = entry.held else {
        return None;
    };
    let key = RowKey {
        table: slot.table,
        key: slot.key,
    };
    let seq = entry.seq;
    Some((key, Kept { row, seq }))
}

#[derive(Clone, Default)]
pub(crate) struct Rows {
    kept: KeptRows,
    pub words: Words,
}

impl Rows {
    /// The row at `key`.
    pub fn get(&self, key: &RowKey) -> Option<Cow<'_, Row>> {
        match self.kept.get(key) {
            Some(Cow::Borrowed(kept)) => Some(Cow::Borrowed(&kept.row)),
            Some(Cow::Owned(kept)) => Some(Cow::Owned(kept.row)),
            None if is_word_table(&key.table) => {
                self.words.get(key).map(|(row, _)| Cow::Owned(row))
            }
            None => None,
        }
    }

    pub fn contains(&self, key: &RowKey) -> bool {
        self.kept.contains_key(key) || (is_word_table(&key.table) && self.words.get(key).is_some())
    }

    /// [`KeptRows::light`]: the rows kept as rows, for whoever moves texts.
    pub fn light(
        &self,
        after: Option<&RowKey>,
        most: usize,
    ) -> Vec<(RowKey, Kept, u64, Option<BodyAt>)> {
        self.kept.light(after, most)
    }

    /// [`KeptRows::ahead`].
    pub fn ahead(&self, keys: &[RowKey]) {
        self.kept.ahead(keys)
    }

    /// [`KeptRows::lying`].
    pub fn lying(&self, key: &RowKey) -> Option<(u64, Option<BodyAt>, u64)> {
        self.kept.lying(key)
    }

    /// The commit that last put the row at `key`.
    pub fn written_at(&self, key: &RowKey) -> Option<u64> {
        match self.kept.get(key) {
            Some(kept) => Some(kept.seq),
            None if is_word_table(&key.table) => self.words.get(key).map(|(_, seq)| seq),
            None => None,
        }
    }

    /// The commit whose steps are applied from here on: a row taken out is marked gone with it.
    pub fn at(&mut self, seq: u64) {
        self.kept.at = seq;
    }

    /// Puts `row` at `key` in commit `seq`; the words and their counts follow in the same step.
    pub fn put(&mut self, kinds: Option<&Kinds>, key: &RowKey, row: Row, seq: u64) {
        self.kept.at = seq;
        if is_word_table(&key.table) {
            match self.words.put(&mut self.kept, kinds, key, &row, seq) {
                Taken::Packed => self.kept.drop_key(key),
                Taken::Keep => self.kept.insert(key.clone(), Kept { row, seq }),
            }
            return;
        }
        let new_kind = row.kind.clone();
        let new = (row.place, &new_kind);
        let old = self.kept.replace(key.clone(), Kept { row, seq });
        self.words.row_changed(
            &self.kept,
            kinds,
            key,
            old.as_ref().map(|(place, kind)| (*place, kind)),
            Some(new),
        );
    }

    /// Takes the row at `key` out.
    pub fn remove(&mut self, kinds: Option<&Kinds>, key: &RowKey) {
        if is_word_table(&key.table) {
            let kept = self.kept.get(key).map(|kept| kept.into_owned().row);
            self.words.remove(&mut self.kept, kinds, key, kept.as_ref());
            self.kept.drop_key(key);
        } else if let Some(old) = self.kept.remove(key) {
            self.words.row_changed(
                &self.kept,
                kinds,
                key,
                Some((old.row.place, &old.row.kind)),
                None,
            );
        }
    }

    /// The table of kinds goes from `was` to `now`.
    pub fn kinds_replaced(&mut self, was: Option<&Kinds>, now: &Kinds) {
        self.words.kinds_replaced(&self.kept, was, now);
    }

    /// The rows of the words that `kept` rows of a word table are read with: `kept` wins where both hold a key.
    fn with_words(
        &self,
        kept: impl Iterator<Item = (Vec<u8>, Row)>,
        words: impl FnOnce() -> Vec<(Vec<u8>, Row)>,
        table: &Name,
        admits: &dyn Fn(&Row) -> bool,
        most: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        if !is_word_table(table) || self.words.rows() == 0 {
            return kept.collect();
        }
        let mut all: BTreeMap<Vec<u8>, Row> =
            words().into_iter().filter(|(_, row)| admits(row)).collect();
        all.extend(kept);
        all.into_iter().take(most).collect()
    }

    /// The rows of `table` whose key begins with `prefix` and that `within` takes, in key order; `most` of them.
    pub fn scan(
        &self,
        table: &Name,
        prefix: &[u8],
        within: &dyn Fn(&[u8]) -> bool,
        admits: &dyn Fn(&Row) -> bool,
        most: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        let start = RowKey {
            table: table.clone(),
            key: prefix.to_vec(),
        };
        let words = || self.words.scan(table, prefix, within);
        if self.kept.below().is_none() {
            let of_table = self
                .kept
                .now
                .range_from(&start)
                .take_while(|(k, _)| k.table == *table && k.key.starts_with(prefix));
            let kept = of_table
                .filter(|(k, _)| within(&k.key))
                .filter(|(_, kept)| admits(&kept.row))
                .take(most)
                .map(|(k, kept)| (k.key.clone(), kept.row.clone()));
            return self.with_words(kept, words, table, admits, most);
        }
        let of_table = self
            .kept
            .from(Some(&start), false)
            .take_while(|(k, _)| k.table == *table && k.key.starts_with(prefix));
        let kept = of_table
            .filter(|(k, _)| within(&k.key))
            .filter(|(_, kept)| admits(&kept.row))
            .take(most)
            .map(|(k, kept)| (k.key, kept.row));
        self.with_words(kept, words, table, admits, most)
    }

    /// The rows of `table` from the key `from` on that stay under `to`, in key order; `most` of them.
    pub fn range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        admits: &dyn Fn(&Row) -> bool,
        most: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        let under = |key: &[u8]| to.is_none_or(|to| key < to);
        let start = RowKey {
            table: table.clone(),
            key: from.to_vec(),
        };
        let words = || {
            let shared = to.map_or(0, |to| {
                from.iter().zip(to).take_while(|(a, b)| a == b).count()
            });
            let within = |key: &[u8]| key >= from && under(key);
            self.words.scan(table, &from[..shared], &within)
        };
        if self.kept.below().is_none() {
            let of_table = self
                .kept
                .now
                .range_from(&start)
                .take_while(|(k, _)| k.table == *table && under(&k.key));
            let kept = of_table
                .filter(|(_, kept)| admits(&kept.row))
                .take(most)
                .map(|(k, kept)| (k.key.clone(), kept.row.clone()));
            return self.with_words(kept, words, table, admits, most);
        }
        let of_table = self
            .kept
            .from(Some(&start), false)
            .take_while(|(k, _)| k.table == *table && under(&k.key));
        let kept = of_table
            .filter(|(_, kept)| admits(&kept.row))
            .take(most)
            .map(|(k, kept)| (k.key, kept.row));
        self.with_words(kept, words, table, admits, most)
    }

    /// The newest rows kept as they are, in memory: every row but those the words stand for, when nothing lies below
    /// (the engine in memory, LMDB, a folder read from one image).
    pub fn kept(&self) -> &TableMap<Kept> {
        self.kept.here()
    }

    /// Every row kept as it is, from `start` on (from the first, with `None`), in key order, through every layer.
    pub fn kept_from<'a>(
        &'a self,
        start: Option<&'a RowKey>,
        passing: bool,
    ) -> Box<dyn Iterator<Item = (RowKey, Kept)> + 'a> {
        self.kept.from(start, passing)
    }

    /// Every row kept as it is, in key order, past what the files of pages cannot give ([`KeptRows::past`]).
    pub fn kept_past<'a>(
        &'a self,
        passed: &'a Passed<'a>,
    ) -> Box<dyn Iterator<Item = Result<(RowKey, Kept), Unread>> + 'a> {
        self.kept.past(passed)
    }

    /// The row at `key` as the files hold it, whatever was changed since they were written.
    pub fn in_files(&self, key: &RowKey) -> Option<Row> {
        self.kept
            .under
            .as_ref()?
            .row_in_files(key)
            .map(|kept| kept.row)
    }

    /// The layers below the newest rows.
    pub fn stand_under(&mut self, under: Option<Arc<Under>>) {
        self.kept.under = under;
    }

    /// Takes the newest rows and the marks of those gone, for the file a compaction writes; none is newest after it.
    pub fn take_newest(&mut self) -> (TableMap<Kept>, SharedMap<RowKey, u64>) {
        (
            std::mem::take(&mut self.kept.now),
            std::mem::take(&mut self.kept.gone),
        )
    }

    /// Every row the words stand for, made, in key order.
    pub fn of_words(&self) -> Vec<(RowKey, Row)> {
        let mut out = Vec::with_capacity(self.words.rows());
        for table in [
            core_rows::words::TABLE_LIST,
            core_rows::words::TABLE_DOCUMENT,
            core_rows::words::TABLE_POSTING,
        ] {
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
        self.kept.now.insert(key, Kept { row, seq: 0 });
    }

    /// The commit that last put the row at `key` of an image.
    pub fn commit_of(&mut self, key: &RowKey, seq: u64) {
        if let Some(kept) = self.kept.now.get_mut(key) {
            kept.seq = seq;
        } else if is_word_table(&key.table) {
            self.words.commit_of(key, seq);
        }
    }

    /// Every row in maps of its own, read through every layer.
    #[cfg(test)]
    pub fn gathered(&self) -> Rows {
        let mut kept = KeptRows {
            at: self.kept.at,
            ..KeptRows::default()
        };
        for (key, row) in self.kept.from(None, true) {
            kept.now.insert(key, row);
        }
        Rows {
            kept,
            words: self.words.clone(),
        }
    }

    /// Reads the file of the words the moment stands on, whole: every row the words stand for, then what the file
    /// keeps beside them to count them ([`Words::sides`]). No row of the vault is read for it, but those of the word
    /// tables kept as rows where the file says there are some.
    pub fn read_words(&mut self) -> Result<(), Unread> {
        let Some(under) = self.kept.under.clone() else {
            return Ok(());
        };
        let Some(lying) = &under.stand.words else {
            return Ok(());
        };
        let (files, key) = (under.stand.files.as_ref(), &under.stand.key);
        let file = PageFile::open(files, key, lying.listed.name)?;
        let unread = |what: &str| Unread::Damaged(format!("the file of the words holds {what}"));
        let (mut commits, mut sides) = (Vec::new(), Sides::default());
        for next in file.ahead(files, key, None) {
            let (slot, entry) = next?;
            match (slot.part, entry.held) {
                (PART_ROWS, Held::Row(row)) => {
                    let key = key_of(&slot);
                    if !self.words.take_in(&key, &row) {
                        return Err(unread("a row that is none of the words"));
                    }
                    commits.push((key, entry.seq));
                }
                (PART_WORD_GUARD, Held::Bytes(bytes)) => drop(sides.guards.insert(slot.key, bytes)),
                (PART_WORD_KINDS, Held::Bytes(bytes)) => {
                    sides.kinds.push((slot.table, slot.key, bytes))
                }
                _ => return Err(unread("an entry that is none of its own")),
            }
        }
        for (key, seq) in &commits {
            self.words.commit_of(key, *seq);
        }
        drop(commits);
        match self.words.settle_from(sides, &self.kept) {
            true => Ok(()),
            false => Err(unread("a count that cannot be read")),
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
