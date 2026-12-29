//! Values a reader computed from the rows of a moment, kept beside the store and never in it: no row, no commit,
//! gone when the store closes. A value is kept with the tables it was read from and is given again only at a
//! moment at which none of those tables has changed since (the Gate's narrowed view keeps the corpus of a word
//! search here, so a search does not sum every word document of the vault at each call).

use core_base::register::Name;
use core_rows::store::{RowIndex, RowKey};
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

/// A kept value: its keeper knows its type.
pub type KeptValue = Arc<dyn Any + Send + Sync>;

/// This many values are kept at most.
const MOST: usize = 4096;

static CHANGE: AtomicU64 = AtomicU64::new(1);

/// The mark of one change being built: never given twice in a process, so two moments that carry the same
/// mark for a table hold the same rows of it.
pub(crate) fn change_mark() -> u64 {
    CHANGE.fetch_add(1, Ordering::Relaxed)
}

/// What is kept for the moments that follow one another from one opened or imaged state.
#[derive(Default)]
pub(crate) struct Kept(RwLock<HashMap<Vec<u8>, (Vec<(Name, u64)>, KeptValue)>>);

impl Kept {
    /// The value kept under `what`, when every table it depended on carries the mark `changed`
    /// gives now. Skips cloning the table list when no read trace is attached.
    pub fn get(&self, what: &[u8], changed: impl Fn(&Name) -> u64) -> Option<KeptValue> {
        let kept = self.0.read().unwrap_or_else(|e| e.into_inner());
        kept.get(what)
            .filter(|(read, _)| read.iter().all(|(table, mark)| changed(table) == *mark))
            .map(|(_, value)| value.clone())
    }

    /// The value kept under `what` and the tables it depended on, when every table carries the
    /// mark `changed` gives now.
    pub fn get_with_tables(
        &self,
        what: &[u8],
        changed: impl Fn(&Name) -> u64,
    ) -> Option<(KeptValue, Vec<Name>)> {
        let kept = self.0.read().unwrap_or_else(|e| e.into_inner());
        kept.get(what)
            .filter(|(read, _)| read.iter().all(|(table, mark)| changed(table) == *mark))
            .map(|(read, value)| {
                (
                    value.clone(),
                    read.iter().map(|(table, _)| table.clone()).collect(),
                )
            })
    }

    /// Keeps `value` under `what` as read from the tables `read` at the marks `changed` gives; a value whose
    /// tables have changed since it was kept goes.
    pub fn put(&self, what: &[u8], read: &BTreeSet<Name>, changed: impl Fn(&Name) -> u64, value: KeptValue) {
        let mut kept = self.0.write().unwrap_or_else(|e| e.into_inner());
        kept.retain(|_, (read, _)| read.iter().all(|(table, mark)| changed(table) == *mark));
        // Any of them is made again when it is asked for: a map this full starts over.
        if kept.len() >= MOST {
            kept.clear();
        }
        kept.insert(what.to_vec(), (read.iter().map(|table| (table.clone(), changed(table))).collect(), value));
    }
}

/// The tables a snapshot was read from while its reads are noted; `whole` once it was read as a whole
/// (every row, the markers, the blobs), which no list of tables covers.
#[derive(Default)]
pub(crate) struct Reads {
    pub tables: BTreeSet<Name>,
    pub whole: bool,
}

const MAX_TRACE_KEYS: usize = 512;
const MAX_TRACE_PREFIXES: usize = 128;
const MAX_TRACE_RANGES: usize = 128;

/// Read footprint recorded when a [`crate::Snapshot`] has a trace attached.
///
/// Captures point keys (including misses), prefixes, row and index ranges, whole-table scans,
/// and full-store reads so a subscription knows which committed rows can alter its answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadTrace {
    pub keys: BTreeSet<RowKey>,
    pub prefixes: BTreeSet<(Name, Vec<u8>)>,
    pub ranges: BTreeSet<(Name, Vec<u8>, Option<Vec<u8>>)>,
    /// Half-open intervals of filed keys, by index name (not table name).
    pub indexed_ranges: BTreeSet<(Name, Vec<u8>, Option<Vec<u8>>)>,
    /// The fallback for a reader that cannot derive an index's keys from a feed item.
    pub index_tables: BTreeMap<Name, Name>,
    pub tables: BTreeSet<Name>,
    pub whole: bool,
}

impl ReadTrace {
    pub fn note_key(&mut self, key: &RowKey) {
        if self.whole || self.tables.contains(&key.table) || self.keys.contains(key) {
            return;
        }
        if self.keys.len() >= MAX_TRACE_KEYS {
            self.note_table(&key.table);
            return;
        }
        self.keys.insert(key.clone());
    }

    pub fn note_prefix(&mut self, table: &Name, prefix: &[u8]) {
        if self.whole || self.tables.contains(table) {
            return;
        }
        if prefix.is_empty() || self.prefixes.len() >= MAX_TRACE_PREFIXES {
            self.note_table(table);
            return;
        }
        self.prefixes.insert((table.clone(), prefix.to_vec()));
    }

    pub fn note_range(&mut self, table: &Name, from: &[u8], to: Option<&[u8]>) {
        if self.whole || self.tables.contains(table) {
            return;
        }
        if (from.is_empty() && to.is_none()) || self.ranges.len() >= MAX_TRACE_RANGES {
            self.note_table(table);
            return;
        }
        self.ranges
            .insert((table.clone(), from.to_vec(), to.map(Vec::from)));
    }

    pub fn trace_indexed_range(&mut self, index: &RowIndex, lo: &[u8], hi: Option<&[u8]>) {
        if self.whole || self.tables.contains(&index.table) {
            return;
        }
        let range = (index.name.clone(), lo.to_vec(), hi.map(Vec::from));
        if self.indexed_ranges.len() >= MAX_TRACE_RANGES && !self.indexed_ranges.contains(&range) {
            self.note_table(&index.table);
            return;
        }
        if self.indexed_ranges.insert(range) {
            self.index_tables
                .entry(index.name.clone())
                .or_insert_with(|| index.table.clone());
        }
    }

    pub fn note_table(&mut self, table: &Name) {
        if self.whole {
            return;
        }
        if self.tables.insert(table.clone()) {
            self.keys.retain(|k| &k.table != table);
            self.prefixes.retain(|(t, _)| t != table);
            self.ranges.retain(|(t, _, _)| t != table);
            self.indexed_ranges
                .retain(|(name, _, _)| self.index_tables.get(name) != Some(table));
            self.index_tables.retain(|_, t| t != table);
        }
    }

    pub fn note_whole(&mut self) {
        self.whole = true;
        self.keys.clear();
        self.prefixes.clear();
        self.ranges.clear();
        self.indexed_ranges.clear();
        self.index_tables.clear();
        self.tables.clear();
    }
}
