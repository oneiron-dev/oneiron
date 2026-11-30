//! The old carriers of erased bytes on this machine (fourth pass; Memory's memory-19).
//!
//! A commit that deletes a row or writes over its body takes the bytes out of the moment readers
//! see, not out of every file. What may still hold them, on this machine, is listed here as data,
//! with what removes each. [`crate::WriteHandle::scrub`] does what the Store itself can do.

use crate::{BlobHash, Compacted};

/// One place on this machine that may still hold bytes the moment no longer has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Carrier {
    /// The records of the log after the last image (the journal's frames; LMDB's `records`):
    /// every body put since that image, also of rows deleted or written over since. Sealed with
    /// the file key. Removed by a compaction.
    Log { bytes: u64 },
    /// The last image, while records after it exist: the rows as they stood at that compaction,
    /// some of which a later record may have deleted. Removed by a compaction.
    Image { generation: u64 },
    /// LMDB only: pages of its file its trees no longer use. They keep the sealed records and
    /// images they held until LMDB reuses them; a compaction frees more of them, it does not
    /// overwrite them. Removed only by a copy of the environment with compaction to a new file,
    /// opened in place of the old one (not built in the trial).
    // TRIAL[store-23]: LMDB keeps old sealed pages after a compaction; the scrub reports them and cannot remove them (no copy-compaction in the trial).
    FreePages { bytes: u64 },
    /// Blob files no use holds any more: a commit dropped the last use and was cut before it
    /// removed the file, or bytes were staged for a commit that never landed. Removed by
    /// [`crate::WriteHandle::scrub`] (and by the sweep of the next open).
    UnusedBlobFiles { hashes: Vec<BlobHash> },
    /// Outside every file the Store names: the disk blocks of files it removed or replaced (an
    /// old journal, an old image, a removed blob file) until the file system reuses them, the
    /// page cache, swap, a snapshot of the file system or a backup of the folder. Sealed with the
    /// same file key, so readable while that key lives. Nothing the Store does removes them; a
    /// new file key for a copy of the store, and the old key retired, makes them unreadable.
    // TRIAL[store-24]: blocks of removed files, the page cache and swap are carriers no Store call removes; only a new file key (Secret's) ends them.
    FreedFileBlocks,
}

/// What removes a carrier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// [`crate::WriteHandle::compact`], which [`crate::WriteHandle::scrub`] calls.
    Compaction,
    /// The removal of blob files no use holds, which [`crate::WriteHandle::scrub`] does.
    RemoveUnusedBlobFiles,
    /// LMDB's copy with compaction to a new file, opened in place of the old (not built).
    CopyCompaction,
    /// Nothing inside the Store: a new file key and the old one retired (Secret and the Gate).
    RetireTheFileKey,
}

impl Carrier {
    /// What removes this carrier.
    pub fn removed_by(&self) -> Removal {
        match self {
            Carrier::Log { .. } | Carrier::Image { .. } => Removal::Compaction,
            Carrier::UnusedBlobFiles { .. } => Removal::RemoveUnusedBlobFiles,
            Carrier::FreePages { .. } => Removal::CopyCompaction,
            Carrier::FreedFileBlocks => Removal::RetireTheFileKey,
        }
    }

    /// True when [`crate::WriteHandle::scrub`] removes it.
    pub fn scrub_removes_it(&self) -> bool {
        matches!(self.removed_by(), Removal::Compaction | Removal::RemoveUnusedBlobFiles)
    }
}

/// What [`crate::WriteHandle::scrub`] did, and what it could not do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scrubbed {
    /// The compaction it ran, when the log after the last image was not empty.
    pub compacted: Option<Compacted>,
    /// The blob files it removed because no use held them.
    pub blob_files_removed: Vec<BlobHash>,
    /// The carriers still there: those the Store cannot remove.
    pub left: Vec<Carrier>,
}
