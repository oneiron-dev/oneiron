//! The wait that wakes on the matching signal (DESIGN.md 3.15; system map `#pillars`: "waits that
//! wake on the matching signal"; RN-8).
//!
//! A parked try has one wait row (`run.wait`, keyed by the try) and one entry in the wait index
//! (`run.wait_index`), keyed by the signal it waits for, then the try. A signal is encoded with
//! its length, so the waits for one row key, one kind or one person are exactly one prefix and a
//! longer key never matches a shorter one. The Gate's `tick` hands [`waking`] the feed entries it
//! read since its cursor: each entry is two look-ups by prefix. Nothing here polls or keeps a timer;
//! a due time is compared with the moment `tick` hands in.

use crate::rows::Stored;
use crate::{KIND_WAIT, KIND_WAIT_INDEX, TABLE_WAIT, TABLE_WAIT_INDEX, TryId, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, FeedEntry, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What a parked try waits for: the one thing that ends the wait.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitFor {
    /// A change of this row in the Store's feed (an ask that settles, a child's result, a line's
    /// hold that lifts: the Gate names the row).
    Row(RowKey),
    /// Any change of a row of this kind in the feed.
    Kind(Name),
    /// A due time, on this machine's recording clock.
    DueTime(Moment),
    /// A person's pause: only that person wakes it, never the feed and never a restart (RN-8).
    Person(Id),
}

impl WaitFor {
    /// The signal as the prefix of its index entries: a tag, the payload's length, the payload.
    fn signal(&self) -> Vec<u8> {
        let (tag, payload): (u8, Vec<u8>) = match self {
            WaitFor::Row(key) => {
                let mut p = key.table.as_str().as_bytes().to_vec();
                p.push(0);
                p.extend_from_slice(&key.key);
                (1, p)
            }
            WaitFor::Kind(kind) => (2, kind.as_str().as_bytes().to_vec()),
            WaitFor::DueTime(at) => (3, at.0.to_be_bytes().to_vec()),
            WaitFor::Person(who) => (4, who.to_stored().to_vec()),
        };
        let mut out = vec![tag];
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(&payload);
        out
    }

    pub(crate) fn index_key(&self, try_id: TryId) -> RowKey {
        let mut key = self.signal();
        key.extend_from_slice(&try_id.0.to_stored());
        RowKey::new(TABLE_WAIT_INDEX, key)
    }

    /// True when `signal` is the one thing this wait waits for, at `now`.
    pub(crate) fn matched_by(&self, signal: &WaitFor, now: Moment) -> bool {
        match (self, signal) {
            (WaitFor::DueTime(due), WaitFor::DueTime(at)) => due == at && *due <= now,
            (mine, given) => mine == given,
        }
    }
}

/// The wait of one parked try. It stays on the try's machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitRow {
    pub try_id: TryId,
    pub waits_for: WaitFor,
    /// Marked when it woke its try: a wait wakes once (RN-8).
    pub used: bool,
}

pub(crate) fn wait_key(try_id: TryId) -> RowKey {
    RowKey::by_id(TABLE_WAIT, try_id.0)
}

pub fn read_wait(view: &dyn View, try_id: TryId) -> Option<WaitRow> {
    view.get(&wait_key(try_id))?.read()
}

pub(crate) fn load_wait(view: &dyn View, try_id: TryId) -> Result<Option<Stored<WaitRow>>, Refusal> {
    let key = wait_key(try_id);
    let Some(row) = view.get(&key) else { return Ok(None) };
    let value = row
        .read()
        .ok_or_else(|| Refusal::new(words::UNREADABLE_ROW, "the stored wait could not be read"))?;
    Ok(Some(Stored { key, row, value }))
}

/// The wait row and its index entry, put in one batch.
pub(crate) fn put_wait(batch: Batch, place: Place, try_id: TryId, waits_for: &WaitFor) -> Batch {
    let row = WaitRow { try_id, waits_for: waits_for.clone(), used: false };
    batch
        .put(Draft::of(wait_key(try_id), KIND_WAIT, place, &row))
        .put(Draft::of(waits_for.index_key(try_id), KIND_WAIT_INDEX, place, &try_id))
}

/// The wait marked used and its index entry removed, in one batch.
pub(crate) fn use_wait(batch: Batch, wait: &Stored<WaitRow>) -> Batch {
    let mut used = wait.value.clone();
    used.used = true;
    wait.expect_unchanged(batch)
        .put(Draft::of(wait.key.clone(), KIND_WAIT, wait.place(), &used))
        .delete(wait.value.waits_for.index_key(wait.value.try_id))
}

/// A wait dropped with its try (a parked try closed): its row and its index entry go.
pub(crate) fn drop_wait(batch: Batch, wait: &Stored<WaitRow>) -> Batch {
    let batch = wait.expect_unchanged(batch).delete(wait.key.clone());
    if wait.value.used { batch } else { batch.delete(wait.value.waits_for.index_key(wait.value.try_id)) }
}

/// The waits that the new feed entries and the moment `now` wake, each once, in try order, with
/// the signal that wakes it (to hand to [`wake`](crate::wake)). A wait for a person is never in
/// the answer (RN-8: "A restart alone wakes nothing that waits for a person").
///
/// A change wakes a wait only when it landed after the commit that wrote the wait (the park): a
/// row written before the try parked on it is not its release. A wait that these entries do not
/// hold was written before them, so every entry is after it.
pub fn waking(view: &dyn View, entries: &[FeedEntry], now: Moment) -> Vec<(TryId, WaitFor)> {
    let parked_at = |try_id: TryId| {
        let wait = wait_key(try_id);
        entries.iter().filter(|e| e.key == wait).map(|e| e.seq).max()
    };
    let mut found: BTreeMap<TryId, WaitFor> = BTreeMap::new();
    let mut look = |signal: WaitFor, seq: u64| {
        let prefix = signal.signal();
        for (_, row) in view.scan(&TABLE_WAIT_INDEX, &prefix) {
            if let Some(try_id) = row.read::<TryId>().filter(|t| parked_at(*t).is_none_or(|parked| seq > parked)) {
                found.entry(try_id).or_insert_with(|| signal.clone());
            }
        }
    };
    for entry in entries {
        look(WaitFor::Row(entry.key.clone()), entry.seq);
        look(WaitFor::Kind(entry.kind.clone()), entry.seq);
    }
    // Due times: the index keeps them in time order under one tag; the scan stops at the first later one.
    for (key, row) in view.scan(&TABLE_WAIT_INDEX, &[3, 0, 0, 0, 8]) {
        let Some(at) = key.get(5..13).and_then(|b| b.try_into().ok()).map(u64::from_be_bytes) else { continue };
        if Moment(at) > now {
            break;
        }
        if let Some(try_id) = row.read::<TryId>() {
            found.entry(try_id).or_insert(WaitFor::DueTime(Moment(at)));
        }
    }
    found
        .into_iter()
        .filter(|(try_id, _)| read_wait(view, *try_id).is_some_and(|w| !w.used))
        .collect()
}
