//! Notion 5: **Store** (DESIGN.md 3.12; step 2, 5.1 row 5; step 3, 1.3).
//!
//! The one decision it hides: the storage engine and the format on disk, on one machine.
//!
//! What it gives (DESIGN.md 3.12, "What it does not do"): a change that lands whole or not at
//! all; tables under a pack's own prefix; an ordered feed of what changed, with a cursor per
//! reader; and bytes of a kind this machine does not know, kept untouched. It does not prove who
//! writes and does not decide what may be destroyed: it is handed a [`Change`] that the Gate has
//! already judged and stamped, and applies it whole.
//!
//! The door, in three parts:
//! - what a verb's body answers with: a [`Batch`] of [`Want`]s and [`Expectation`]s. A body never
//!   writes (DESIGN.md 4.7);
//! - what a reader gets: a [`View`], one moment of the vault;
//! - what the Gate hands down: a [`Change`], through the ONE [`WriteHandle`] of an open store.
//!   `Store::open*` gives that handle once; nothing below the Gate may hold it (step 2, 4.1 rule 1).
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`RowKey`], [`Stamp`],
//! [`Row`], [`Draft`], [`Want`], [`Expected`], [`Expectation`], [`Batch`], [`View`], [`Op`],
//! [`Change`], [`Committed`], [`Marker`], [`FeedEntry`], [`Store::open_in_memory`],
//! [`Store::snapshot`], [`Store::markers`], [`Store::feed_since`], [`WriteHandle::apply`],
//! [`Snapshot`], the words in [`words`], and everything in [`kinds`] (the declaration of a kind of row).
//!
//! Built on that surface (the builder's part):
//! - engines behind one private trait (`engine`): the journal on disk (`journal`: one sealed,
//!   framed record per commit, fsync on every commit, replay at open), LMDB (`lmdb`, with the
//!   feature `lmdb`) and the engine in memory; [`Store::open`], `Store::open_lmdb` and
//!   [`Store::open_in_memory`] are the same door over each;
//! - compaction ([`WriteHandle::compact`]): one sealed image of the whole state and a fresh log
//!   after it, safe at every step (crash points of a compaction beside those of a commit);
//! - the proof of a commit ([`ProofOfCommit`], from [`WriteHandle::apply_proved`]) that Secret's
//!   [`core_secret::CommitProof`] asks for (SE-7);
//! - a bounded range read on every [`View`] ([`View::scan_range`]);
//! - the writer lock (ST-1), the format stamp (ST-4), crash points under the feature
//!   `crash-points` (ST-2);
//! - the feed with a cursor per reader, moved by [`Op::Acknowledge`] and [`Op::Resync`], pruned by
//!   [`WriteHandle::prune_feed`], answering [`words::FEED_GAP`] (ST-8);
//! - the table of kinds ([`WriteHandle::set_kinds`]) and a [`Snapshot`] mode that shows only rows
//!   of known kinds (ST-7); a reader never keeps a row that left its sight: a put under another
//!   kind is told as a delete under the old kind first, and a table that makes a kind known or
//!   unknown puts every reader in a gap (the mend of the pilot's finding PF-1, store-20);
//! - the off-record [`Overlay`] (ST-6); large bytes beside the rows ([`BlobHash`]);
//! - step 3's table 1.3 as four [`Life`](core_base::register::Life) statics and [`INVARIANTS`];
//! - fourth pass: the witness of a commit in its proof ([`WriteHandle::take_witness_key`]); a
//!   blob's use that names its row ([`Op::UseBlobFor`]), the list of blobs in use and a read of
//!   a blob from a raw snapshot ([`Store::blob_at`]); what may still hold erased bytes on this
//!   machine ([`Store::old_carriers`]) and what the Store removes of it ([`WriteHandle::scrub`]).
//!
//! Left out: an entity's text document with stamped edits (DESIGN.md 3.12); see `NOTES.md`.

#![deny(unsafe_code)]

pub mod kinds;
pub use kinds::{DocumentForm, FromOwnArchive, Indexed, KindDecl, OverLive, Shape, Travel};

mod carriers;
mod door;
mod engine;
mod files;
mod journal;
#[cfg(feature = "lmdb")]
mod lmdb;
mod life;
mod overlay;
mod state;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_second_pass;
#[cfg(test)]
mod tests_third_pass;
#[cfg(test)]
mod tests_fourth_pass;

pub use carriers::{Carrier, Removal, Scrubbed};
pub use door::{Compacted, FeedPage, ProofOfCommit, Snapshot, SnapshotMode, Store, WriteHandle};
pub use life::{
    CHANGE_LIFE, ChangeMove, ChangeState, FEED_PLACE_LIFE, FeedMove, FeedPlace, INVARIANTS, OVERLAY_LIFE,
    OverlayMove, OverlayState, STORE_LIFE, StoreMove, StoreState,
};
pub use overlay::{Overlay, SavedStretch};
pub use state::{Cursor, FeedItem};

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_scope::{Moment, Place};
use serde::{Deserialize, Serialize};

/// The words a refusal of the Store can end in.
pub mod words {
    use core_base::register::Name;
    /// An expectation of the change no longer holds (GA-6: refused, not merged).
    pub const STALE: Name = Name::new("store.stale");
    /// A marker was cleared with a token that is no longer the marker's (ST-3).
    pub const MARKER_NOT_YOURS: Name = Name::new("store.marker_not_yours");
    /// Another process holds the writer lock (ST-1).
    pub const WRITER_LOCKED: Name = Name::new("store.writer_locked");
    /// The format stamp on disk is not exactly this build's (ST-4).
    pub const FORMAT_MISMATCH: Name = Name::new("store.format_mismatch");
    /// The files could not be read or written.
    pub const IO: Name = Name::new("store.io");
    /// A reader's cursor is older than the feed that is kept (ST-8).
    pub const FEED_GAP: Name = Name::new("store.feed_gap");
    /// The key handed in does not open this store's files.
    pub const KEY_MISMATCH: Name = Name::new("store.key_mismatch");
    /// A record of the journal before its last one cannot be read; nothing is dropped (ST-2).
    pub const DAMAGED: Name = Name::new("store.damaged");
    /// The engine stopped after a write that failed (or at a crash point); the store must be
    /// opened again, and the journal then holds each change whole or not at all.
    pub const STOPPED: Name = Name::new("store.stopped");
    /// A reader that has no place in the feed yet: it takes a fresh state first (ST-8).
    pub const NO_CURSOR: Name = Name::new("store.no_cursor");
    /// A cursor would move back (ST-8).
    pub const CURSOR_BACK: Name = Name::new("store.cursor_back");
    /// A cursor would move past the last commit.
    pub const CURSOR_AHEAD: Name = Name::new("store.cursor_ahead");
    /// A change uses large bytes that were never staged.
    pub const BLOB_MISSING: Name = Name::new("store.blob_missing");
    /// A change drops a use of large bytes that no row uses.
    pub const BLOB_NOT_IN_USE: Name = Name::new("store.blob_not_in_use");
    /// A stretch to save names a turn that is not in the overlay.
    pub const NOT_IN_OVERLAY: Name = Name::new("store.not_in_overlay");
    /// A use of large bytes names a row that is not there (fourth pass).
    pub const BLOB_ROW_MISSING: Name = Name::new("store.blob_row_missing");
    /// The bytes of a blob are read from a raw snapshot only: a blob is content (fourth pass).
    pub const RAW_VIEW_ONLY: Name = Name::new("store.raw_view_only");
}

/// Every word of [`words`], for the build's check that no word is declared twice.
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        STALE,
        MARKER_NOT_YOURS,
        WRITER_LOCKED,
        FORMAT_MISMATCH,
        IO,
        FEED_GAP,
        KEY_MISMATCH,
        DAMAGED,
        STOPPED,
        NO_CURSOR,
        CURSOR_BACK,
        CURSOR_AHEAD,
        BLOB_MISSING,
        BLOB_NOT_IN_USE,
        NOT_IN_OVERLAY,
        BLOB_ROW_MISSING,
        RAW_VIEW_ONLY,
    ]
}

pub const PURPOSE_ROW_VERSION: Purpose = Purpose::new("store.row_version");
pub const PURPOSE_MARKER: Purpose = Purpose::new("store.marker");

/// The key of one row: a table and a key inside it. A pack's tables sit under the pack's own
/// name as a prefix (`mail.message`); the Gate checks that, the Store does not judge.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RowKey {
    pub table: Name,
    pub key: Vec<u8>,
}

impl RowKey {
    pub fn new(table: Name, key: impl Into<Vec<u8>>) -> RowKey {
        RowKey { table, key: key.into() }
    }
    /// A row keyed by an id.
    pub fn by_id(table: Name, id: Id) -> RowKey {
        RowKey { table, key: id.to_stored().to_vec() }
    }
}

/// Who, when and on what basis: written by the Gate on every row, never by a body
/// (DESIGN.md 4.4: a pack may never "stamp who, when or on what basis").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// The proved person, machine or pack that acted.
    pub who: Id,
    /// The recording clock, read inside the write.
    pub when: Moment,
    /// The act this row was written by (the id of its receipt).
    pub basis: Id,
    /// The machine the act was applied on.
    pub machine: Id,
}

/// A stored row: its kind, its place, its stamp, and a body the Store does not read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// The declared kind of row. A kind this machine does not know is kept untouched (ST-7).
    pub kind: Name,
    /// Where the row sits. Every row carries its place.
    pub place: Place,
    pub stamp: Stamp,
    pub body: Vec<u8>,
}

impl Row {
    /// The version of this row: an id of all its bytes. Used in an [`Expectation`].
    pub fn version(&self) -> Id {
        let place = postcard::to_allocvec(&self.place).expect("a place encodes");
        let stamp = postcard::to_allocvec(&self.stamp).expect("a stamp encodes");
        Id::of(PURPOSE_ROW_VERSION, &[self.kind.as_str().as_bytes(), &place, &stamp, &self.body])
    }
    /// Reads the body as a value.
    pub fn read<T: for<'a> Deserialize<'a>>(&self) -> Option<T> {
        postcard::from_bytes(&self.body).ok()
    }
}

/// A row a body wants written: everything but the stamp.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub key: RowKey,
    pub kind: Name,
    pub place: Place,
    pub body: Vec<u8>,
}

impl Draft {
    /// A draft whose body is the encoding of `value`.
    pub fn of<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Draft {
        Draft { key, kind, place, body: postcard::to_allocvec(value).expect("a row body encodes") }
    }
}

/// One thing a body wants changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Want {
    Put(Draft),
    Delete(RowKey),
    /// Work owed after the commit (an index to fill, a held act to resume): a marker is written
    /// in the same commit and `tick` picks it up (step 3, "A marker, not a callback").
    Owe { work: Name, key: Vec<u8> },
}

/// What a body expects to be still true of one row when its batch is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Expected {
    Absent,
    Present,
    /// The row is there with exactly this [`Row::version`].
    Version(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expectation {
    pub key: RowKey,
    pub is: Expected,
}

/// What a verb's body answers with: the rows it wants changed and what it expects to be still
/// true. The Gate applies it whole in one commit, or refuses a stale one (DESIGN.md 4.7; GA-6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Batch {
    pub expects: Vec<Expectation>,
    pub wants: Vec<Want>,
}

impl Batch {
    pub fn new() -> Batch {
        Batch::default()
    }
    pub fn expect(mut self, key: RowKey, is: Expected) -> Batch {
        self.expects.push(Expectation { key, is });
        self
    }
    pub fn put(mut self, draft: Draft) -> Batch {
        self.wants.push(Want::Put(draft));
        self
    }
    pub fn delete(mut self, key: RowKey) -> Batch {
        self.wants.push(Want::Delete(key));
        self
    }
    pub fn owe(mut self, work: Name, key: impl Into<Vec<u8>>) -> Batch {
        self.wants.push(Want::Owe { work, key: key.into() });
        self
    }
    /// Joins another batch onto this one (the Gate joins the body's batch with its own rows).
    pub fn and(mut self, mut other: Batch) -> Batch {
        self.expects.append(&mut other.expects);
        self.wants.append(&mut other.wants);
        self
    }
    pub fn is_empty(&self) -> bool {
        self.wants.is_empty()
    }
}

/// One moment of the vault, for reading. A reader keeps one moment (ST-5).
///
/// The Gate hands a body a view that is already narrowed to what the caller may see; such a
/// narrowed view implements this same trait.
pub trait View {
    fn get(&self, key: &RowKey) -> Option<Row>;
    /// The rows of `table` whose key starts with `prefix`, in key order.
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)>;
    /// The number of the last commit this view sees.
    fn seq(&self) -> u64;
    /// The rows of `table` with a key from `from` (included) up to `to` (left out; `None`: to
    /// the end of the table), at most `limit` of them, in key order (schedule-8: "what is due"
    /// is a range of an index keyed by time, not a prefix).
    ///
    /// The body given here reads [`View::scan`] over the longest prefix the two ends share and
    /// cuts in memory, so every view has it; a view over a real range read replaces it
    /// ([`Snapshot`] does).
    fn scan_range(&self, table: &Name, from: &[u8], to: Option<&[u8]>, limit: usize) -> Vec<(Vec<u8>, Row)> {
        // Every key k with from <= k < to begins with the prefix that `from` and `to` share.
        let shared = match to {
            Some(to) => from.iter().zip(to).take_while(|(a, b)| a == b).count(),
            None => 0,
        };
        self.scan(table, &from[..shared])
            .into_iter()
            .filter(|(k, _)| k.as_slice() >= from && to.is_none_or(|to| k.as_slice() < to))
            .take(limit)
            .collect()
    }
}

/// A marker of work owed, as stored. It leaves only when the work it names is done, and only
/// by the worker that took exactly this marker (ST-3): the token changes whenever it is rewritten.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub work: Name,
    pub key: Vec<u8>,
    pub token: Id,
}

/// The key of large bytes kept beside the rows: the plain BLAKE3 hash of the bytes
/// (`core_base::fingerprint::file_hash`), so that two rows with the same bytes share one copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BlobHash(pub [u8; 32]);

impl BlobHash {
    pub fn of(bytes: &[u8]) -> BlobHash {
        BlobHash(core_base::fingerprint::file_hash(bytes))
    }
    /// Hex text of the hash (64 characters): the name of its file beside the rows.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// One step of a change, as the Gate hands it down: stamped and judged.
///
/// The first four are the fixed surface. The others were added by the builder of this crate:
/// a cursor of the feed and the count of a blob's uses change only inside a commit, so they are
/// steps of a change like any row.
// TRIAL[store-11]: four variants added to the fixed enum; a `match` on Op outside this crate needs them or a `_` arm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    Put { key: RowKey, row: Row },
    Delete { key: RowKey },
    /// Write (or rewrite) the marker for this work and key.
    Owe { work: Name, key: Vec<u8> },
    /// Clear a marker, if it is still the one that was taken.
    Clear { work: Name, key: Vec<u8>, token: Id },
    /// Move a reader's cursor forward to the commit `through`, whose entries it has taken
    /// (ST-8: never back, never past the last commit). `at` is when, by the recording clock.
    Acknowledge { reader: Vec<u8>, through: u64, at: Moment },
    /// Put a reader's cursor at the moment of a fresh state it took (`through` is that
    /// snapshot's [`View::seq`]): for a reader told [`words::FEED_GAP`], or a new reader (ST-8).
    Resync { reader: Vec<u8>, through: u64, at: Moment },
    /// One more row uses the blob with this hash; it must have been staged
    /// ([`WriteHandle::stage_blob`]).
    // TRIAL[store-10]: a body's Batch cannot say that a row uses large bytes (Want is fixed), so the Gate adds UseBlob and DropBlob.
    UseBlob { hash: BlobHash },
    /// One row fewer uses it. When no row uses it, its file goes after the commit. It takes
    /// away only a use written without a row's key.
    DropBlob { hash: BlobHash },
    /// The row at `key` uses the blob with this hash (fourth pass; store-10, replica-28): a use
    /// that names its row, so the row's delete drops it and an erase finds the row's files. The
    /// row must stand when the step runs (earlier steps of the change count); a row uses a blob
    /// once, so a second use of the same row and blob changes nothing. The blob must have been
    /// staged, as for [`Op::UseBlob`].
    // TRIAL[store-22]: a use that names its row is a new op beside UseBlob, which the Gate (not a body's Batch) writes; DropBlob no longer takes away a row's use.
    UseBlobFor { key: RowKey, hash: BlobHash },
    /// The row at `key` no longer uses the blob (its body changed); refused when it does not.
    DropBlobFor { key: RowKey, hash: BlobHash },
}

/// A change the Gate has judged and stamped. The Store applies it whole or not at all (ST-2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Change {
    pub expects: Vec<Expectation>,
    pub ops: Vec<Op>,
}

impl Change {
    /// Stamps a body's batch. Called by the Gate; the stamp is the Gate's.
    pub fn from_batch(batch: Batch, stamp: &Stamp) -> Change {
        let ops = batch
            .wants
            .into_iter()
            .map(|w| match w {
                Want::Put(d) => Op::Put {
                    key: d.key,
                    row: Row { kind: d.kind, place: d.place, stamp: *stamp, body: d.body },
                },
                Want::Delete(key) => Op::Delete { key },
                Want::Owe { work, key } => Op::Owe { work, key },
            })
            .collect();
        Change { expects: batch.expects, ops }
    }
}

/// The answer to a change that landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Committed {
    /// The number of this commit on this machine. It only goes up.
    pub seq: u64,
}

/// One entry of the feed of what changed, in commit order on this machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedEntry {
    pub seq: u64,
    pub key: RowKey,
    /// The kind of the row that was put; for a delete, the kind of the row that was there. A
    /// put that changes the kind at a key is two entries of one commit: a delete under the old
    /// kind, then the put under the new one (store-20).
    pub kind: Name,
    pub deleted: bool,
}

// ---------------------------------------------------------------------------------------------
// The Store's own rows
// ---------------------------------------------------------------------------------------------

/// The table of this copy's own facts.
pub const TABLE_COPY: Name = Name::new("store.copy");
/// The storage id of this copy, written in the first commit (step 2, 4.5). It is not the vault's id.
pub const KIND_STORAGE_ID: Name = Name::new("store.storage_id");
/// The table of the readers' cursors (ST-8). Its rows stay on this machine and are kept beside
/// the vault's rows, never in a [`View`] (see [`Cursor`]).
pub const TABLE_FEED_CURSOR: Name = Name::new("store.feed_cursor");

const STORAGE_ID_KEY: &[u8] = b"storage_id";

/// The kinds the Store itself keeps rows of.
pub fn kinds() -> Vec<KindDecl> {
    let mut storage_id = KindDecl::new(KIND_STORAGE_ID, TABLE_COPY, Shape::Table)
        .stays_on_one_machine("the storage id names this copy of the vault, not the vault");
    storage_id.over_live = OverLive::NotImaged;
    vec![storage_id]
}

/// The row of the first commit that names this copy (step 2, 4.5: "Store: a storage id of this
/// copy"). The id is made by the Gate from randomness Secret hands it.
pub fn storage_id_draft(storage_id: Id, place: Place) -> Draft {
    Draft::of(RowKey::new(TABLE_COPY, STORAGE_ID_KEY), KIND_STORAGE_ID, place, &storage_id)
}

/// The storage id of this copy, once the first commit is in.
pub fn read_storage_id(view: &dyn View) -> Option<Id> {
    view.get(&RowKey::new(TABLE_COPY, STORAGE_ID_KEY))?.read()
}
