//! Values a reader computed from the rows of a moment, kept beside the store and never in it: no row, no commit,
//! gone when the store closes. A value is kept with the tables it was read from and is given again only at a
//! moment at which none of those tables has changed since (the Gate's narrowed view keeps the corpus of a word
//! search here, so a search does not sum every word document of the vault at each call).

use core_base::register::Name;
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// A kept value: its keeper knows its type.
pub type KeptValue = Arc<dyn Any + Send + Sync>;

static CHANGE: AtomicU64 = AtomicU64::new(1);

/// The mark of one change being built: never given twice in a process, so two moments that carry the same
/// mark for a table hold the same rows of it.
pub(crate) fn change_mark() -> u64 {
    CHANGE.fetch_add(1, Ordering::Relaxed)
}

/// What is kept for the moments that follow one another from one opened or imaged state.
#[derive(Default)]
pub(crate) struct Kept(Mutex<BTreeMap<Vec<u8>, (Vec<(Name, u64)>, KeptValue)>>);

impl Kept {
    /// The value kept under `what`, when every table it was read from carries the mark `changed` gives now.
    pub fn get(&self, what: &[u8], changed: impl Fn(&Name) -> u64) -> Option<KeptValue> {
        let kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        kept.get(what).filter(|(read, _)| read.iter().all(|(table, mark)| changed(table) == *mark)).map(|(_, value)| value.clone())
    }

    /// Keeps `value` under `what` as read from the tables `read` at the marks `changed` gives; a value whose
    /// tables have changed since it was kept goes.
    pub fn put(&self, what: &[u8], read: &BTreeSet<Name>, changed: impl Fn(&Name) -> u64, value: KeptValue) {
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|_, (read, _)| read.iter().all(|(table, mark)| changed(table) == *mark));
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
