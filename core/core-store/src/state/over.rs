//! The maps of a moment over the files (row `a-vault-is-larger-than-its-memory`).
//!
//! With no files below (the engine in memory, LMDB) a moment is its maps, as it always was. On
//! the journal a moment is three layers, read from the top: the newest changes (the maps of
//! [`State`], with [`Lower::gone`] for what was taken out and a layer below may still hold);
//! the changes a compaction is writing ([`Written`], until its file is in the list); and the
//! files ([`Stand`]). A read that the files cannot answer leaves its reason in the moment's
//! [`Fault`] and answers as if nothing were there: whoever commits or answers asks for it first.

use super::{FeedItem, Filed, MarkerKey, State};
use crate::pages::file::{Entry, Held, Slot, Unread};
use crate::pages::merge::{Merge, Run};
use crate::pages::stand::{Begin, Fault, PassBodies, Stand};
use crate::pages::{
    PART_BLOB_ROW_USES, PART_BLOB_ROWS, PART_BLOB_USES, PART_FEED, PART_INDEX, PART_MARKERS,
    PART_ROWS,
};
use crate::rows::Kept;
use crate::shared::{SharedList, SharedMap, TableMap};
use crate::{BlobHash, Marker, RowKey};
use core_base::fingerprint::Id;
use core_base::register::Name;
#[cfg(test)]
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::iter::Peekable;
use std::sync::Arc;

/// The table the Store files its own entries under, where an entry has no table of its own.
pub(crate) const OWN: Name = Name::new("store.kept");

/// Two byte strings as one key, in the order of the pair: a zero byte of the first is written
/// with `0xff` after it, and `0, 1` ends it.
fn paired(first: &[u8], second: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(first.len() + second.len() + 2);
    for byte in first {
        out.push(*byte);
        if *byte == 0 {
            out.push(0xff);
        }
    }
    out.extend_from_slice(&[0, 1]);
    out.extend_from_slice(second);
    out
}

fn unpaired(key: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut first = Vec::new();
    let mut at = 0;
    loop {
        match (*key.get(at)?, key.get(at + 1)) {
            (0, Some(0xff)) => {
                first.push(0);
                at += 2;
            }
            (0, Some(1)) => return Some((first, key[at + 2..].to_vec())),
            (0, _) => return None,
            (byte, _) => {
                first.push(byte);
                at += 1;
            }
        }
    }
}

pub(crate) fn row_slot(key: &RowKey) -> Slot {
    Slot {
        part: PART_ROWS,
        table: key.table.clone(),
        key: key.key.clone(),
    }
}

/// How one map of the moment lies in the files: its part, and its keys and values as slots and
/// bytes. The order of the slots is the order of the keys.
pub(crate) trait InFiles {
    const PART: u8;
    type Key: Ord + Clone;
    type Value: Clone;
    fn slot(key: &Self::Key) -> Slot;
    fn key(slot: Slot) -> Option<Self::Key>;
    fn held(value: &Self::Value) -> Held;
    fn value(slot: &Slot, held: Held) -> Option<Self::Value>;
    fn written(written: &Written) -> &SharedMap<Self::Key, Self::Value>;
}

fn bytes_of(held: Held) -> Option<Vec<u8>> {
    match held {
        Held::Bytes(bytes) => Some(bytes),
        _ => None,
    }
}

fn count_of(held: Held) -> Option<u64> {
    Some(u64::from_le_bytes(bytes_of(held)?.try_into().ok()?))
}

/// The markers of work owed.
pub(crate) enum Markers {}

impl InFiles for Markers {
    const PART: u8 = PART_MARKERS;
    type Key = MarkerKey;
    type Value = Marker;
    fn slot((work, key): &MarkerKey) -> Slot {
        Slot {
            part: PART_MARKERS,
            table: work.clone(),
            key: key.clone(),
        }
    }
    fn key(slot: Slot) -> Option<MarkerKey> {
        Some((slot.table, slot.key))
    }
    fn held(marker: &Marker) -> Held {
        Held::Bytes([&marker.token.to_stored()[..], &marker.key].concat())
    }
    fn value(slot: &Slot, held: Held) -> Option<Marker> {
        // Its token, then the key it was written with; its work is its slot's table.
        let bytes = bytes_of(held)?;
        let (token, key) = bytes.split_at_checked(33)?;
        Some(Marker {
            work: slot.table.clone(),
            key: key.to_vec(),
            token: Id::from_stored(token)?,
        })
    }
    fn written(written: &Written) -> &SharedMap<MarkerKey, Marker> {
        &written.markers
    }
}

/// How many uses each blob has.
pub(crate) enum BlobUses {}

impl InFiles for BlobUses {
    const PART: u8 = PART_BLOB_USES;
    type Key = BlobHash;
    type Value = u64;
    fn slot(hash: &BlobHash) -> Slot {
        Slot {
            part: PART_BLOB_USES,
            table: OWN,
            key: hash.0.to_vec(),
        }
    }
    fn key(slot: Slot) -> Option<BlobHash> {
        Some(BlobHash(slot.key.try_into().ok()?))
    }
    fn held(uses: &u64) -> Held {
        Held::Bytes(uses.to_le_bytes().to_vec())
    }
    fn value(_: &Slot, held: Held) -> Option<u64> {
        count_of(held)
    }
    fn written(written: &Written) -> &SharedMap<BlobHash, u64> {
        &written.blob_uses
    }
}

/// How many of a blob's uses were written with a row's key.
pub(crate) enum BlobRowUses {}

impl InFiles for BlobRowUses {
    const PART: u8 = PART_BLOB_ROW_USES;
    type Key = BlobHash;
    type Value = u64;
    fn slot(hash: &BlobHash) -> Slot {
        Slot {
            part: PART_BLOB_ROW_USES,
            table: OWN,
            key: hash.0.to_vec(),
        }
    }
    fn key(slot: Slot) -> Option<BlobHash> {
        Some(BlobHash(slot.key.try_into().ok()?))
    }
    fn held(uses: &u64) -> Held {
        Held::Bytes(uses.to_le_bytes().to_vec())
    }
    fn value(_: &Slot, held: Held) -> Option<u64> {
        count_of(held)
    }
    fn written(written: &Written) -> &SharedMap<BlobHash, u64> {
        &written.blob_row_uses
    }
}

/// The blobs each row uses.
pub(crate) enum BlobRows {}

impl InFiles for BlobRows {
    const PART: u8 = PART_BLOB_ROWS;
    type Key = RowKey;
    type Value = BTreeSet<BlobHash>;
    fn slot(key: &RowKey) -> Slot {
        Slot {
            part: PART_BLOB_ROWS,
            table: key.table.clone(),
            key: key.key.clone(),
        }
    }
    fn key(slot: Slot) -> Option<RowKey> {
        Some(RowKey {
            table: slot.table,
            key: slot.key,
        })
    }
    fn held(used: &BTreeSet<BlobHash>) -> Held {
        Held::Bytes(used.iter().flat_map(|hash| hash.0).collect())
    }
    fn value(_: &Slot, held: Held) -> Option<BTreeSet<BlobHash>> {
        let bytes = bytes_of(held)?;
        let (hashes, rest) = bytes.as_chunks::<32>();
        rest.is_empty()
            .then(|| hashes.iter().map(|hash| BlobHash(*hash)).collect())
    }
    fn written(written: &Written) -> &SharedMap<RowKey, BTreeSet<BlobHash>> {
        &written.blob_rows
    }
}

/// The entries of the kept indexes.
pub(crate) enum Indexed {}

impl InFiles for Indexed {
    const PART: u8 = PART_INDEX;
    type Key = Filed;
    type Value = ();
    fn slot((index, filed, row): &Filed) -> Slot {
        Slot {
            part: PART_INDEX,
            table: index.clone(),
            key: paired(filed, row),
        }
    }
    fn key(slot: Slot) -> Option<Filed> {
        let (filed, row) = unpaired(&slot.key)?;
        Some((slot.table, filed, row))
    }
    fn held(_: &()) -> Held {
        Held::Bytes(Vec::new())
    }
    fn value(_: &Slot, held: Held) -> Option<()> {
        bytes_of(held).map(|_| ())
    }
    fn written(written: &Written) -> &SharedMap<Filed, ()> {
        &written.filed
    }
}

/// The slot of the `n`th feed item of commit `seq`: the feed lies in the files as a run by commit number.
fn feed_slot(seq: u64, n: u32) -> Slot {
    Slot {
        part: PART_FEED,
        table: OWN,
        key: [&seq.to_be_bytes()[..], &n.to_be_bytes()].concat(),
    }
}

fn feed_item(held: Held) -> Option<FeedItem> {
    core_rows::form::decode(&bytes_of(held)?).ok()
}

/// The newest changes of a moment at the time a compaction took them: what its file is written
/// from, and what readers read below the changes made since, until the file is in the list.
#[derive(Default)]
pub(crate) struct Written {
    /// The last commit they hold.
    pub seq: u64,
    pub rows: TableMap<Kept>,
    pub rows_gone: SharedMap<RowKey, u64>,
    pub markers: SharedMap<MarkerKey, Marker>,
    pub blob_uses: SharedMap<BlobHash, u64>,
    pub blob_row_uses: SharedMap<BlobHash, u64>,
    pub blob_rows: SharedMap<RowKey, BTreeSet<BlobHash>>,
    pub filed: SharedMap<Filed, ()>,
    pub feed: SharedList<FeedItem>,
    pub gone: SharedMap<Slot, u64>,
}

/// Two runs in slot order as one; a slot is in one of them only.
struct Both<A: Iterator, B: Iterator> {
    a: Peekable<A>,
    b: Peekable<B>,
}

impl<A: Iterator<Item = (Slot, Entry)>, B: Iterator<Item = (Slot, Entry)>> Iterator for Both<A, B> {
    type Item = (Slot, Entry);
    fn next(&mut self) -> Option<(Slot, Entry)> {
        match (self.a.peek(), self.b.peek()) {
            (Some((a, _)), Some((b, _))) if b < a => self.b.next(),
            (None, _) => self.b.next(),
            _ => self.a.next(),
        }
    }
}

fn both<'a>(
    a: impl Iterator<Item = (Slot, Entry)> + 'a,
    b: impl Iterator<Item = (Slot, Entry)> + 'a,
) -> Box<dyn Iterator<Item = (Slot, Entry)> + 'a> {
    Box::new(Both {
        a: a.peekable(),
        b: b.peekable(),
    })
}

fn slots_of<'a, M: InFiles + 'a>(
    map: &'a SharedMap<M::Key, M::Value>,
    seq: u64,
) -> impl Iterator<Item = (Slot, Entry)> + 'a {
    map.iter().map(move |(key, value)| {
        (
            M::slot(key),
            Entry {
                seq,
                held: M::held(value),
            },
        )
    })
}

impl Written {
    /// True when the file of rows has something to hold.
    pub fn holds_rows(&self) -> bool {
        let made_only = self.gone.iter().all(|(slot, _)| slot.part == PART_INDEX);
        !(self.rows.iter().next().is_none()
            && self.rows_gone.len() == 0
            && self.markers.len() == 0
            && self.blob_uses.len() == 0
            && self.blob_row_uses.len() == 0
            && self.blob_rows.len() == 0
            && self.feed.len() == 0
            && made_only)
    }

    /// The sorted run of the file that holds rows and what is kept beside them: every part but
    /// the entries of the indexes, with an entry "gone" for each slot taken out.
    pub fn run(&self) -> Box<dyn Iterator<Item = (Slot, Entry)> + '_> {
        let seq = self.seq;
        let gone = |(slot, seq): (&Slot, &u64)| {
            (
                slot.clone(),
                Entry {
                    seq: *seq,
                    held: Held::Gone,
                },
            )
        };
        let rows = self.rows.iter().map(|(key, kept)| {
            (
                row_slot(key),
                Entry {
                    seq: kept.seq,
                    held: Held::Row(kept.row.clone()),
                },
            )
        });
        let rows_gone = self.rows_gone.iter().map(|(key, seq)| {
            (
                row_slot(key),
                Entry {
                    seq: *seq,
                    held: Held::Gone,
                },
            )
        });
        let mut n = (0, 0);
        let feed = self.feed.iter().map(move |item| {
            n = if n.0 == item.entry.seq {
                (n.0, n.1 + 1)
            } else {
                (item.entry.seq, 0)
            };
            let stored = core_rows::form::encode(item).expect("a feed item encodes");
            (
                feed_slot(n.0, n.1),
                Entry {
                    seq: n.0,
                    held: Held::Bytes(stored),
                },
            )
        });
        let here = both(rows, rows_gone)
            .chain(slots_of::<Markers>(&self.markers, seq))
            .chain(slots_of::<BlobUses>(&self.blob_uses, seq))
            .chain(feed)
            .chain(slots_of::<BlobRows>(&self.blob_rows, seq))
            .chain(slots_of::<BlobRowUses>(&self.blob_row_uses, seq));
        both(
            here,
            self.gone
                .iter()
                .filter(|(slot, _)| slot.part != PART_INDEX)
                .map(gone),
        )
    }

    /// The sorted run of the file made from rows: the entries of the kept indexes.
    pub fn run_made(&self) -> Box<dyn Iterator<Item = (Slot, Entry)> + '_> {
        let gone = |(slot, seq): (&Slot, &u64)| {
            (
                slot.clone(),
                Entry {
                    seq: *seq,
                    held: Held::Gone,
                },
            )
        };
        both(
            slots_of::<Indexed>(&self.filed, self.seq),
            self.gone
                .iter()
                .filter(|(slot, _)| slot.part == PART_INDEX)
                .map(gone),
        )
    }

    /// True when the file made from rows has something to hold.
    pub fn makes(&self) -> bool {
        self.filed.len() > 0 || self.gone.iter().any(|(slot, _)| slot.part == PART_INDEX)
    }
}

/// What lies below the newest changes of a moment on the journal.
#[derive(Clone)]
pub(crate) struct Under {
    /// The changes a compaction is writing, in memory until its file is in the list.
    pub written: Option<Arc<Written>>,
    pub stand: Arc<Stand>,
    pub fault: Fault,
}

impl Under {
    /// True when nothing of `part` lies below the newest changes.
    pub fn all_here(&self, part: u8) -> bool {
        self.written.is_none() && self.stand.of(part).is_empty()
    }

    /// What the files hold under `slot`; a read that fails is noted and answers `None`.
    pub fn in_files(&self, slot: &Slot) -> Option<Entry> {
        match self.stand.get(slot) {
            Ok(held) => held.filter(|entry| entry.held != Held::Gone),
            Err(unread) => {
                self.fault.note(unread);
                None
            }
        }
    }

    /// The row at `key` below the newest changes.
    pub fn row(&self, key: &RowKey) -> Option<Kept> {
        if let Some(written) = &self.written {
            if let Some(kept) = written.rows.get(key) {
                return Some(kept.clone());
            }
            if written.rows_gone.contains_key(key) {
                return None;
            }
        }
        self.row_in_files(key)
    }

    /// The row at `key` as the files hold it, whatever was changed since they were written.
    pub fn row_in_files(&self, key: &RowKey) -> Option<Kept> {
        let slot = row_slot(key);
        let entry = self.in_files(&slot)?;
        self.kept_of(&slot, entry)
    }

    /// The row an entry of the files holds, with its body where that left its page. A body that cannot be read is
    /// noted like any read that fails, and answers `None`.
    pub fn kept_of(&self, slot: &Slot, entry: Entry) -> Option<Kept> {
        self.kept_or_noted(self.stand.whole(slot, entry))
    }

    /// [`Under::kept_of`] for a pass over many rows: the pages of bodies it opens are held by `pass`
    /// and not by the cache, and no unit wakes ([`Stand::whole_in_a_pass_with`]).
    pub fn kept_in_a_pass_with(
        &self,
        pass: &mut PassBodies,
        slot: &Slot,
        entry: Entry,
    ) -> Option<Kept> {
        self.kept_or_noted(self.stand.whole_in_a_pass_with(pass, slot, entry))
    }

    fn kept_or_noted(&self, whole: Result<Entry, Unread>) -> Option<Kept> {
        match whole {
            Ok(Entry {
                seq,
                held: Held::Row(row),
            }) => Some(Kept { row, seq }),
            Ok(_) => None,
            Err(unread) => {
                self.fault.note(unread);
                None
            }
        }
    }

    /// The rows at `keys` are about to be read ([`Stand::ahead`]); what could not be asked ahead is told by the
    /// read that follows.
    pub fn ahead(&self, keys: &[RowKey]) {
        let slots: Vec<Slot> = keys.iter().map(row_slot).collect();
        let _ = self.stand.ahead(&slots);
    }

    /// False when nothing below the newest changes can hold the row at `key`, by the filters alone.
    pub fn may_hold_row(&self, key: &RowKey) -> bool {
        self.written
            .as_ref()
            .is_some_and(|written| written.rows.contains_key(key))
            || self.stand.may_hold(&row_slot(key))
    }

    fn get<M: InFiles>(&self, key: &M::Key, slot: &Slot) -> Option<M::Value> {
        if let Some(written) = &self.written {
            if let Some(value) = M::written(written).get(key) {
                return Some(value.clone());
            }
            if written.gone.contains_key(slot) {
                return None;
            }
        }
        M::value(slot, self.in_files(slot)?.held)
    }

    fn try_get<M: InFiles>(&self, key: &M::Key, slot: &Slot) -> Result<Option<M::Value>, Unread> {
        if let Some(written) = &self.written {
            if let Some(value) = M::written(written).get(key) {
                return Ok(Some(value.clone()));
            }
            if written.gone.contains_key(slot) {
                return Ok(None);
            }
        }
        let held = self
            .stand
            .get(slot)?
            .filter(|entry| entry.held != Held::Gone);
        Ok(held.and_then(|entry| M::value(slot, entry.held)))
    }

    fn may_hold<M: InFiles>(&self, key: &M::Key, slot: &Slot) -> bool {
        self.written
            .as_ref()
            .is_some_and(|written| M::written(written).contains_key(key))
            || self.stand.may_hold(slot)
    }
}

/// One layer over those below it, both in slot order: an entry above stands for its slot, and
/// what `hidden` names of the layers below is gone.
pub(crate) struct Over<'a, A: Iterator<Item = (Slot, Entry)>> {
    above: Peekable<A>,
    below: Peekable<Run<'a>>,
    hidden: Box<dyn Fn(&Slot) -> bool + 'a>,
}

impl<'a, A: Iterator<Item = (Slot, Entry)> + 'a> Over<'a, A> {
    pub fn run(above: A, below: Run<'a>, hidden: impl Fn(&Slot) -> bool + 'a) -> Run<'a> {
        Box::new(Over {
            above: above.peekable(),
            below: below.peekable(),
            hidden: Box::new(hidden),
        })
    }
}

impl<A: Iterator<Item = (Slot, Entry)>> Iterator for Over<'_, A> {
    type Item = Result<(Slot, Entry), Unread>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let from_above = match (self.above.peek(), self.below.peek()) {
                (None, None) => return None,
                (_, Some(Err(_))) => return self.below.next(),
                (Some(_), None) => true,
                (None, Some(Ok(_))) => false,
                (Some((above, _)), Some(Ok((below, _)))) => above <= below,
            };
            if from_above {
                let (slot, entry) = self.above.next()?;
                if self
                    .below
                    .peek()
                    .is_some_and(|below| below.as_ref().is_ok_and(|(below, _)| *below == slot))
                {
                    self.below.next();
                }
                return Some(Ok((slot, entry)));
            }
            match self.below.next()? {
                Ok((slot, _)) if (self.hidden)(&slot) => {}
                given => return Some(given),
            }
        }
    }
}

/// What a moment needs to read below its newest changes: the slots taken out that a layer
/// below may still hold, each with the commit that took it, and the layers below.
#[derive(Clone, Default)]
pub(crate) struct Lower {
    pub gone: SharedMap<Slot, u64>,
    /// `None`: nothing is below, the maps of the moment are the whole of it.
    pub under: Option<Arc<Under>>,
}

impl Lower {
    fn below(&self, part: u8) -> Option<&Under> {
        self.under.as_deref().filter(|under| !under.all_here(part))
    }

    /// What the moment holds under `key` of the map `now`.
    pub fn get<M: InFiles>(
        &self,
        now: &SharedMap<M::Key, M::Value>,
        key: &M::Key,
    ) -> Option<M::Value> {
        if let Some(value) = now.get(key) {
            return Some(value.clone());
        }
        let under = self.below(M::PART)?;
        let slot = M::slot(key);
        if self.gone.contains_key(&slot) {
            return None;
        }
        under.get::<M>(key, &slot)
    }

    /// What the moment holds under `key` of the map `now`, returning any page read failure
    /// directly instead of turning it into `None`.
    pub fn try_get<M: InFiles>(
        &self,
        now: &SharedMap<M::Key, M::Value>,
        key: &M::Key,
    ) -> Result<Option<M::Value>, Unread> {
        if let Some(value) = now.get(key) {
            return Ok(Some(value.clone()));
        }
        let Some(under) = self.below(M::PART) else {
            return Ok(None);
        };
        let slot = M::slot(key);
        if self.gone.contains_key(&slot) {
            return Ok(None);
        }
        under.try_get::<M>(key, &slot)
    }

    pub fn has<M: InFiles>(&self, now: &SharedMap<M::Key, M::Value>, key: &M::Key) -> bool {
        now.contains_key(key) || self.get::<M>(now, key).is_some()
    }

    /// Puts `value` under `key`.
    pub fn put<M: InFiles>(
        &mut self,
        now: &mut SharedMap<M::Key, M::Value>,
        key: M::Key,
        value: M::Value,
    ) {
        if self.gone.len() > 0 {
            let slot = M::slot(&key);
            if self.gone.contains_key(&slot) {
                self.gone.remove(&slot);
            }
        }
        now.insert(key, value);
    }

    /// Takes what is under `key` out, in commit `seq`, and gives it.
    pub fn take<M: InFiles>(
        &mut self,
        now: &mut SharedMap<M::Key, M::Value>,
        key: &M::Key,
        seq: u64,
    ) -> Option<M::Value> {
        let here = if now.contains_key(key) {
            now.remove(key)
        } else {
            None
        };
        let Some(under) = self.under.clone().filter(|under| !under.all_here(M::PART)) else {
            return here;
        };
        let slot = M::slot(key);
        if self.gone.contains_key(&slot) {
            return here;
        }
        let below = if here.is_some() {
            None
        } else {
            under.get::<M>(key, &slot)
        };
        if under.may_hold::<M>(key, &slot) {
            self.gone.insert(slot, seq);
        }
        here.or(below)
    }

    /// The entries of the map `now` from `start` on (from the first, with `None`), in key order.
    pub fn from<'a, M: InFiles + 'a>(
        &'a self,
        now: &'a SharedMap<M::Key, M::Value>,
        start: Option<&'a M::Key>,
    ) -> Box<dyn Iterator<Item = (M::Key, M::Value)> + 'a> {
        fn here<'a, M: InFiles + 'a>(
            map: &'a SharedMap<M::Key, M::Value>,
            start: Option<&'a M::Key>,
        ) -> Box<dyn Iterator<Item = (&'a M::Key, &'a M::Value)> + 'a> {
            match start {
                Some(start) => Box::new(map.range_from(start)),
                None => Box::new(map.iter()),
            }
        }
        let Some(under) = self.below(M::PART) else {
            return Box::new(
                here::<M>(now, start).map(|(key, value)| (key.clone(), value.clone())),
            );
        };
        let slots = |map: &'a SharedMap<M::Key, M::Value>| {
            here::<M>(map, start).map(|(key, value)| {
                (
                    M::slot(key),
                    Entry {
                        seq: 0,
                        held: M::held(value),
                    },
                )
            })
        };
        let from = start.map(M::slot);
        let begin = from.as_ref().map_or(Begin::Part(M::PART), Begin::At);
        let mut below: Run<'a> =
            Box::new(Merge::new(under.stand.runs(M::PART, begin, false), false));
        if let Some(written) = &under.written {
            below = Over::run(slots(M::written(written)), below, |slot| {
                written.gone.contains_key(slot)
            });
        }
        let all = Over::run(slots(now), below, |slot| self.gone.contains_key(slot));
        let of_part = under
            .fault
            .ending(all)
            .take_while(|(slot, _)| slot.part == M::PART);
        Box::new(of_part.filter_map(|(slot, entry)| {
            let value = M::value(&slot, entry.held)?;
            Some((M::key(slot)?, value))
        }))
    }

    /// The feed after commit `after`, in commit order: what the files hold of it, then what a
    /// compaction is writing, then the newest. Nothing at or before `pruned` is given: the files
    /// keep such entries until a merge cuts them from the front.
    pub fn feed_after<'a>(
        &'a self,
        now: &'a SharedList<FeedItem>,
        after: u64,
        pruned: u64,
    ) -> Box<dyn Iterator<Item = FeedItem> + 'a> {
        let newest = now.after(move |item| item.entry.seq <= after).cloned();
        let Some(under) = self.below(PART_FEED) else {
            return Box::new(newest);
        };
        let after_below = after.max(pruned);
        let first = feed_slot(after_below.saturating_add(1), 0);
        let in_files = Merge::new(under.stand.runs(PART_FEED, Begin::At(&first), false), false);
        let in_files = under
            .fault
            .ending(in_files)
            .take_while(|(slot, _)| slot.part == PART_FEED)
            .filter_map(|(_, entry)| feed_item(entry.held));
        let written = under.written.as_ref().map(|written| {
            written
                .feed
                .after(move |item| item.entry.seq <= after_below)
                .cloned()
        });
        let fault = under.fault.clone();
        let after_files = written
            .into_iter()
            .flatten()
            .chain(newest)
            .take_while(move |_| fault.seen().is_none());
        Box::new(in_files.chain(after_files))
    }

    /// The moment's lower layers with a cell of their own for what a read could not give.
    pub fn with_fault(&self, fault: &Fault) -> Lower {
        let under = self.under.as_ref().map(|under| {
            Arc::new(Under {
                fault: fault.clone(),
                ..(**under).clone()
            })
        });
        Lower {
            gone: self.gone.clone(),
            under,
        }
    }

    /// The first read of the files that failed for this moment, if one did.
    pub fn fault(&self) -> Option<Unread> {
        self.under.as_ref().and_then(|under| under.fault.seen())
    }
}

impl State {
    /// The moment with `fault` as its cell for what a read of the files could not give.
    pub fn with_fault(&self, fault: &Fault) -> State {
        let mut own = self.clone();
        if self.lower.under.is_some() {
            own.lower = self.lower.with_fault(fault);
            own.rows.stand_under(own.lower.under.clone());
        }
        own
    }

    /// The moment with a cell of its own for what a read of the files could not give.
    pub fn with_own_fault(&self) -> State {
        self.with_fault(&Fault::default())
    }

    /// The moment standing on `under` (the same layers for every map of it).
    pub fn set_under(&mut self, under: Option<Arc<Under>>) {
        self.rows.stand_under(under.clone());
        self.lower.under = under;
    }

    /// The moment as a compaction leaves it for the writer: its newest changes set apart as the
    /// layer being written, read below the changes made from here on, and nothing newer yet.
    /// `None` for a moment with no files below, or one whose changes are being written already.
    pub fn frozen(&self) -> Option<(State, Arc<Written>)> {
        let under = self
            .lower
            .under
            .as_ref()
            .filter(|under| under.written.is_none())?;
        let mut live = self.clone();
        let (rows, rows_gone) = live.rows.take_newest();
        let written = Arc::new(Written {
            seq: self.seq,
            rows,
            rows_gone,
            markers: std::mem::take(&mut live.markers),
            blob_uses: std::mem::take(&mut live.blob_uses),
            blob_row_uses: std::mem::take(&mut live.blob_row_uses),
            blob_rows: std::mem::take(&mut live.blob_rows),
            filed: std::mem::take(&mut live.filed),
            feed: std::mem::take(&mut live.feed),
            gone: std::mem::take(&mut live.lower.gone),
        });
        let under = Under {
            written: Some(written.clone()),
            stand: under.stand.clone(),
            fault: Fault::default(),
        };
        live.set_under(Some(Arc::new(under)));
        Some((live, written))
    }

    /// True when in-memory index entries or index tombstones have not yet been flushed to files.
    pub fn has_unflushed_index(&self) -> bool {
        self.filed.len() > 0
            || self
                .lower
                .gone
                .iter()
                .any(|(slot, _)| slot.part == PART_INDEX)
    }

    /// The moment on a new list of files: what was being written is in them now.
    /// Any unregistered `pending` indexes can no longer rely on an incremental diff against
    /// `in_files` after rows are flushed into files, so clear `pending` and `unfiled` to force
    /// a clean full rebuild when registered later.
    pub fn standing_on(&mut self, stand: Arc<Stand>) {
        self.pending = Arc::new(Vec::new());
        self.unfiled = SharedMap::default();
        self.rows.words.stand_on(&stand);
        self.set_under(Some(Arc::new(Under {
            written: None,
            stand,
            fault: Fault::default(),
        })));
    }

    /// The files this moment stands on, when it stands on files.
    pub fn stand(&self) -> Option<&Arc<Stand>> {
        self.lower.under.as_ref().map(|under| &under.stand)
    }

    /// The feed after commit `after` that this moment keeps, in commit order.
    pub fn feed_after(&self, after: u64) -> Box<dyn Iterator<Item = FeedItem> + '_> {
        self.lower
            .feed_after(&self.feed, after, self.pruned_through)
    }
}

#[cfg(test)]
impl State {
    /// The whole moment in maps of its own, read through every layer: what a proof compares
    /// two moments by, wherever each keeps its rows.
    pub fn gathered(&self) -> State {
        let lower = &self.lower;
        let mut whole = self.clone();
        whole.rows = self.rows.gathered();
        whole.markers = lower
            .from::<Markers>(&self.markers, None)
            .collect::<BTreeMap<_, _>>()
            .into();
        whole.blob_uses = lower
            .from::<BlobUses>(&self.blob_uses, None)
            .collect::<BTreeMap<_, _>>()
            .into();
        whole.blob_rows = lower
            .from::<BlobRows>(&self.blob_rows, None)
            .collect::<BTreeMap<_, _>>()
            .into();
        let uses = lower.from::<BlobRowUses>(&self.blob_row_uses, None);
        whole.blob_row_uses = uses.collect::<BTreeMap<_, _>>().into();
        whole.filed = lower
            .from::<Indexed>(&self.filed, None)
            .collect::<BTreeMap<_, _>>()
            .into();
        whole.feed = SharedList::default();
        for item in self.feed_after(0) {
            whole.feed.push(item);
        }
        whole.lower = Lower::default();
        assert!(
            self.lower.fault().is_none(),
            "a moment gathered whole reads every page"
        );
        whole
    }
}
