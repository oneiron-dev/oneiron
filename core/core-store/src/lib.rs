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
//! - the writer lock (ST-1), the format stamp (ST-4), and the steps of ST-2 told to the store's
//!   files ([`StoreFiles::step_done`]), where a proof stops a commit or a compaction;
//! - the feed with a cursor per reader, moved by [`Op::Acknowledge`] and [`Op::Resync`], pruned by
//!   [`WriteHandle::prune_feed`], answering [`words::FEED_GAP`] (ST-8);
//! - the table of kinds ([`WriteHandle::set_kinds`]) and a [`Snapshot`] mode that shows only rows
//!   of known kinds (ST-7); a reader never keeps a row that left its sight: a put under another
//!   kind is told as a delete under the old kind first, and a table that makes a kind known or
//!   unknown puts every reader in a gap (the mend of the pilot's finding PF-1, store-20);
//! - large bytes beside the rows ([`BlobHash`]);
//! - step 3's table 1.3 as four [`Life`](core_base::register::Life) statics and [`INVARIANTS`];
//! - fourth pass: the witness of a commit in its proof ([`WriteHandle::take_witness_key`]); a
//!   blob's use that names its row ([`Op::UseBlobFor`]), the list of blobs in use and a read of
//!   a blob from a raw snapshot ([`Store::blob_at`]); what may still hold erased bytes on this
//!   machine ([`Store::old_carriers`]) and what the Store removes of it ([`WriteHandle::scrub`]).
//!
//! - core wave: one boundary for the store's files ([`StoreFiles`], [`FolderFiles`]; a files value
//!   serves one open), with the step adapter a proof hands in ([`StepFiles`], [`StopAfter`]); the
//!   held writer ([`WriteHandle::apply_judged`]); and the constraints of the store as three risky
//!   Settings ([`setting_keys`]), relaxed only by the value the Gate hands in ([`Relaxed`]).
//!
//! Left out: an entity's text document with stamped edits (DESIGN.md 3.12); see `NOTES.md`.

#![deny(unsafe_code)]

mod carriers;
mod constraints;
mod door;
mod engine;
mod files;
mod folder;
mod held;
mod journal;
mod kept;
#[cfg(feature = "lmdb")]
mod lmdb;
mod life;
mod pages;
mod shared;
mod snapshot_slot;
mod state;
mod step_files;
mod unpacked;
mod rows;
#[cfg(test)]
mod sums_tests;
mod word_rows;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_second_pass;
#[cfg(test)]
mod tests_third_pass;
#[cfg(test)]
mod tests_fourth_pass;
#[cfg(test)]
mod tests_files_boundary;
#[cfg(test)]
mod tests_fifth_pass;
#[cfg(test)]
mod tests_constraints;
#[cfg(test)]
mod tests_sixth_pass;
#[cfg(test)]
mod tests_reader_open;
// The folder tests use Unix-only std calls.
#[cfg(all(test, unix))]
mod tests_folder;
#[cfg(test)]
mod tests_index;
#[cfg(test)]
mod tests_whole_count;
#[cfg(test)]
mod tests_concurrent_reads;

pub use carriers::{Carrier, Removal, Scrubbed};
pub use constraints::{KEY_REFUSE_A_SECOND_OPEN, KEY_REFUSE_A_STALE_CHANGE, KEY_REFUSE_A_TOKEN_USED_TWICE, Relaxed, setting_keys};
pub use engine::{CommitStep, CompactionStep, StoreStep};
pub use journal::paged::{COLD_UNIT_SEGMENT_MAX_BYTES, COLD_UNIT_SEGMENT_SEAL_BYTES};
pub use files::{FolderFiles, LockTaken, StoreFiles};
pub use files::{VolumePlacement, WorkspaceJournal};
pub use folder::{FolderLease, MaterializationLeaseV1, MaterializedFile, WorkspaceState};
pub use kept::{KeptValue, ReadTrace};
pub use door::{
    BlobRangeOutcome, DEFAULT_READ_WAIT, Landed, NameSource, TableCount, UnreadTables, WholeCount,
};
pub use door::{
    Compacted, FeedPage, OpenedAs, ProofOfCommit, Snapshot, SnapshotMode, Store, WriteHandle,
    journal_bytes_by_kind, rows_read, thread_rows_read, trace_images, write_times,
};
#[cfg(feature = "lmdb")]
pub use lmdb::{DEFAULT_LMDB_MAX_READERS, LmdbOptions};
pub use life::{
    CHANGE_LIFE, ChangeMove, ChangeState, FEED_PLACE_LIFE, FeedMove, FeedPlace, INVARIANTS, OVERLAY_LIFE,
    OverlayMove, OverlayState, STORE_LIFE, StoreMove, StoreState,
};
pub use state::{Cursor, FeedItem};
pub use step_files::{StepFiles, StopAfter};
pub use pages::cache::Counted as PagesHeld;
pub use door::WordIndexKept;
pub use pages::packing::{CopyKept, CopyPacking, CopyPair, CopyPlace, TextKept, TextsMoved};
pub use pages::packing::{LargeKept, LargeListCopy, LargeListEntry, LargeMoved, PackCodec};
pub use unpacked::{Unpacked, UnpackedFile, unpack};

// The Store's plain values live in `core-rows` (one definition); named here for the crates that hold the engine.
pub use core_rows::store::*;
