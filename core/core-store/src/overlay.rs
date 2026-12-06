//! The off-record overlay (DESIGN.md 3.12; ARCH-0052; step 3, 1.3; ST-6).
//!
//! While a stretch of talk is off the record, its turns live in an overlay in RAM over one
//! moment of the store. Nothing in the overlay reaches the journal, the feed, a marker, an
//! index, another machine or an export: the overlay has no path to the engine at all. A stretch
//! is kept only by saving it, which hands its turns back as a [`Batch`] that goes through the
//! Gate like any write; the turns leave the overlay only once that commit is seen.
//!
//! Who may go off the record (a person on the room's roster) and who may save (a holder of the
//! vault's write Grant) is the Gate's to judge (ARCH-0052 `#d5`); this type keeps the life.

use crate::door::Snapshot;
use crate::life::{OVERLAY_LIFE, OverlayMove, OverlayState};
use crate::{Batch, Draft, Row, RowKey, View, words};
use core_base::register::{Name, Refusal};
use std::collections::BTreeMap;

/// An overlay in RAM over one moment of the store.
// OPEN[A2-04]: built as "memory only": nothing of the overlay is ever written to a disk of the engine; another answer would add a sealed spill file here.
pub struct Overlay {
    state: OverlayState,
    base: Snapshot,
    rows: BTreeMap<RowKey, Row>,
}

/// A stretch handed back for saving: the batch for the Gate, and the turns as they were when
/// saved, so that a turn written again in the meantime stays in the overlay.
#[derive(Clone, Debug)]
pub struct SavedStretch {
    pub batch: Batch,
    kept: Vec<(RowKey, Row)>,
}

impl Overlay {
    /// The move "go off the record": an empty overlay over `base` (the Gate passes the moment
    /// it narrowed for the room).
    pub fn go_off_the_record(base: Snapshot) -> Result<Overlay, Refusal> {
        let state = OVERLAY_LIFE.go(OverlayState::NoOverlay, OverlayMove::GoOffTheRecord, OverlayState::Live)?;
        Ok(Overlay { state, base, rows: BTreeMap::new() })
    }

    pub fn state(&self) -> OverlayState {
        self.state
    }

    /// A turn written off the record, stamped by the Gate. It replaces an earlier one at its key.
    pub fn write(&mut self, key: RowKey, row: Row) -> Result<(), Refusal> {
        self.state = OVERLAY_LIFE.go(self.state, OverlayMove::WriteOffTheRecord, OverlayState::Live)?;
        self.rows.insert(key, row);
        Ok(())
    }

    /// Reads over a newer moment of the store from now on.
    pub fn rebase(&mut self, base: Snapshot) {
        self.base = base;
    }

    /// The turns in the overlay, in key order.
    pub fn entries(&self) -> impl Iterator<Item = (&RowKey, &Row)> {
        self.rows.iter()
    }

    /// The move "save a stretch", first half: the kept turns as a batch for the Gate. The turns
    /// stay in the overlay until [`Overlay::confirm_saved`] sees them committed.
    pub fn save_stretch(&self, keys: &[RowKey]) -> Result<SavedStretch, Refusal> {
        if !OVERLAY_LIFE.allows(self.state, OverlayMove::SaveAStretch) {
            return Err(Refusal::new(core_base::register::WORD_NO_SUCH_MOVE, "the overlay is gone"));
        }
        let mut batch = Batch::new();
        let mut kept = Vec::with_capacity(keys.len());
        for key in keys {
            let Some(row) = self.rows.get(key) else {
                return Err(Refusal::new(words::NOT_IN_OVERLAY, format!("a turn of {} is not in the overlay", key.table)));
            };
            batch = batch.put(Draft::new(key.clone(), row.kind.clone(), row.place, row.body.clone()).with_readers(row.readers.clone()));
            kept.push((key.clone(), row.clone()));
        }
        Ok(SavedStretch { batch, kept })
    }

    /// The move "save a stretch", second half: drops from the overlay each saved turn that
    /// `after` (a moment taken after the commit) holds with the same kind, place, body and readers, and
    /// that was not written again in the overlay since. Gives how many turns were dropped; a
    /// commit that did not land drops none.
    pub fn confirm_saved(&mut self, saved: &SavedStretch, after: &dyn View) -> Result<usize, Refusal> {
        self.state = OVERLAY_LIFE.go(self.state, OverlayMove::SaveAStretch, OverlayState::Live)?;
        let mut dropped = 0;
        for (key, row) in &saved.kept {
            let landed = after
                .get(key)
                .is_some_and(|r| r.kind == row.kind && r.place == row.place && r.body == row.body && r.readers == row.readers);
            if landed && self.rows.get(key) == Some(row) {
                if let Some(mut gone) = self.rows.remove(key) {
                    gone.body.fill(0);
                }
                dropped += 1;
            }
        }
        Ok(dropped)
    }

    /// The move "close, stop or crash": what was not saved is gone. A stop or a crash is the
    /// same end without this call: the overlay is in RAM only, and its drop clears it.
    pub fn close(mut self) -> Result<(), Refusal> {
        self.state = OVERLAY_LIFE.go(self.state, OverlayMove::CloseStopOrCrash, OverlayState::Gone)?;
        Ok(())
    }
}

// TRIAL[store-12]: "stop or crash" is no move anyone calls: it is this drop (or the end of the process), where no refusal can be returned.
impl Drop for Overlay {
    fn drop(&mut self) {
        for row in self.rows.values_mut() {
            row.body.fill(0);
        }
        self.rows.clear();
    }
}

impl View for Overlay {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.rows.get(key).cloned().or_else(|| self.base.get(key))
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut merged: BTreeMap<Vec<u8>, Row> = self.base.scan(table, prefix).into_iter().collect();
        let start = RowKey { table: table.clone(), key: prefix.to_vec() };
        for (k, r) in self.rows.range(start..).take_while(|(k, _)| &k.table == table && k.key.starts_with(prefix)) {
            merged.insert(k.key.clone(), r.clone());
        }
        merged.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        self.base.seq()
    }
    /// The first `limit` keys of the two together are among the first `limit` of each, so the
    /// base is read with its own range read.
    fn scan_range(&self, table: &Name, from: &[u8], to: Option<&[u8]>, limit: usize) -> Vec<(Vec<u8>, Row)> {
        let mut merged: BTreeMap<Vec<u8>, Row> = self.base.scan_range(table, from, to, limit).into_iter().collect();
        let start = RowKey { table: table.clone(), key: from.to_vec() };
        let own = self
            .rows
            .range(start..)
            .take_while(|(k, _)| &k.table == table && to.is_none_or(|to| k.key.as_slice() < to))
            .take(limit);
        for (k, r) in own {
            merged.insert(k.key.clone(), r.clone());
        }
        merged.into_iter().take(limit).collect()
    }
}
