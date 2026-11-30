//! The storage engine behind the door: a private trait, so that another engine can replace the
//! journal without touching [`crate::Store`] or [`crate::WriteHandle`].
//!
//! Three engines implement it: the journal on disk (`crate::journal`), LMDB (`crate::lmdb`, with
//! the feature `lmdb`) and the engine in memory below. The door keeps the moment that readers
//! see and applies every change itself (`crate::state`); an engine makes a record durable, keeps
//! one sealed image of the whole state with the log of records after it, keeps large bytes, and
//! holds the crash seam of ST-2.

use crate::{BlobHash, words};
use core_base::register::Refusal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Takes a lock. A poisoned lock still holds a whole value: every value behind one is replaced
/// in a single assignment, so a panic elsewhere cannot leave half of it written.
pub(crate) fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

// TRIAL[store-18]: the trait covers durability only (records, one image, blobs); reads never reach the engine, so LMDB fits as a sealed log, not as the store of rows it is built to be.
pub(crate) trait Engine: Send + Sync {
    /// Makes one record durable as record `number` of this store. After a crash the record is
    /// there whole or not at all.
    fn append(&self, number: u64, plain: &[u8]) -> Result<(), Refusal>;
    /// Keeps `image` (the whole state, as the door encodes it) as the store's one image, and
    /// starts a fresh log after it whose first record will be `first_record`. Interrupted at any
    /// step, the store opens to the image and log before it or to the ones after it, never a mix.
    fn compact(&self, first_record: u64, image: &[u8]) -> Result<(), Refusal>;
    /// The bytes of the records kept after the last image: what an open replays one by one.
    fn log_bytes(&self) -> u64;
    /// Rewrites the engine's own file without its free pages, when it keeps such pages (LMDB,
    /// store-23). True when it did; the journal and the engine in memory keep none.
    fn copy_compact(&self) -> Result<bool, Refusal> {
        Ok(false)
    }
    /// Keeps large bytes under their hash, before the commit that uses them.
    fn stage_blob(&self, hash: &BlobHash, plain: &[u8]) -> Result<(), Refusal>;
    fn has_blob(&self, hash: &BlobHash) -> bool;
    fn read_blob(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal>;
    /// Removes the bytes of a blob no row uses (after the commit that dropped the last use).
    fn remove_blob(&self, hash: &BlobHash) -> Result<(), Refusal>;
    /// At open: removes every blob that no row uses (staged for a commit that never landed, or
    /// freed by a commit that stopped before it removed the file).
    fn sweep_blobs(&self, in_use: &dyn Fn(&BlobHash) -> bool) -> Result<(), Refusal>;
    fn seam(&self) -> &Seam;
    /// The hashes of every blob whose bytes this engine keeps now, used or not (fourth pass).
    fn blob_files(&self) -> Result<Vec<BlobHash>, Refusal>;
    /// What this engine keeps beside the moment that may hold bytes the moment no longer has.
    fn facts(&self) -> EngineFacts;
}

/// What an engine says of its own files, for [`crate::Store::old_carriers`] (fourth pass).
#[derive(Clone, Copy, Debug)]
pub(crate) struct EngineFacts {
    /// False for the engine in memory: nothing it keeps outlives the process.
    pub on_disk: bool,
    /// The generation of the image the log follows (0: no image yet).
    pub image_generation: u64,
    /// LMDB only: the bytes of its file that are not in use by its trees (free pages, which keep
    /// what they held until LMDB reuses them).
    pub free_page_bytes: Option<u64>,
}

/// What an engine on disk gives the door at open: the image (when a compaction made one) and
/// the plain bytes of every record after it, in order, numbered from `first_record`.
pub(crate) struct Opened {
    pub image: Option<Vec<u8>>,
    pub first_record: u64,
    pub records: Vec<Vec<u8>>,
}

/// The head of a log, sealed as piece 0: which image the log follows and the number of its first
/// record. Generation 0 follows no image. Both engines on disk keep it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LogHead {
    pub generation: u64,
    pub first_record: u64,
    /// The BLAKE3 hash of the sealed image the log follows.
    pub image: Option<[u8; 32]>,
}

pub(crate) const HEAD_TEXT: &[u8] = b"core-store log head";
/// Images are sealed under numbers with bit 62 set: never a record's number (small), never a
/// blob's (bit 63 set).
const IMAGE_PIECE_BIT: u64 = 1 << 62;

pub(crate) fn image_piece(generation: u64) -> u64 {
    IMAGE_PIECE_BIT | generation
}

impl LogHead {
    pub fn first() -> LogHead {
        LogHead { generation: 0, first_record: 1, image: None }
    }

    pub fn plain(&self) -> Vec<u8> {
        let mut out = HEAD_TEXT.to_vec();
        out.extend(postcard::to_allocvec(self).expect("a log head encodes"));
        out
    }

    /// Reads a head opened with the key. `None` when the bytes are not a head.
    pub fn read(plain: &[u8]) -> Option<LogHead> {
        let rest = plain.strip_prefix(HEAD_TEXT)?;
        let head: LogHead = postcard::from_bytes(rest).ok()?;
        let consistent = (head.generation == 0) == head.image.is_none() && head.first_record >= 1;
        consistent.then_some(head)
    }
}

/// The steps of one commit, in order. The engine can be made to stop after any of them as if
/// the process died there (ST-2's crash points).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommitStep {
    /// The expectations hold and the next moment is built in memory. Nothing is written.
    Checked,
    /// The record is encoded and sealed. Nothing is written.
    Sealed,
    /// Part of the record is written: half a frame in the journal; in LMDB, the put inside a
    /// transaction that is not committed.
    PartWritten,
    /// The whole record is written, not yet made durable (journal: not flushed; LMDB: not
    /// committed).
    Written,
    /// The record is durable (journal: fsync; LMDB: the transaction committed).
    Synced,
    /// Readers see the new moment.
    Published,
    /// The files of blobs that no row uses any more are removed.
    BlobsFreed,
}

/// The steps of one compaction, in order: each a crash point like a commit's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompactionStep {
    /// The image is encoded and sealed. Nothing is written.
    ImageSealed,
    /// Part of the image is written (journal: half of a temporary file; LMDB: inside a
    /// transaction that is not committed).
    ImagePartWritten,
    /// The whole image is written and flushed under a temporary name.
    ImageWritten,
    /// The image has its own name beside the old one; no log names it yet.
    ImageInPlace,
    /// The fresh log that names the new image is written and flushed under a temporary name.
    LogWritten,
    /// The fresh log is in place of the old one: from here an open reads the new image.
    LogInPlace,
    /// The old image is removed.
    OldImageRemoved,
}

#[cfg(any(test, feature = "crash-points"))]
impl CommitStep {
    pub(crate) const ALL: [CommitStep; 7] = [
        CommitStep::Checked,
        CommitStep::Sealed,
        CommitStep::PartWritten,
        CommitStep::Written,
        CommitStep::Synced,
        CommitStep::Published,
        CommitStep::BlobsFreed,
    ];
    pub(crate) fn name(self) -> &'static str {
        match self {
            CommitStep::Checked => "checked",
            CommitStep::Sealed => "sealed",
            CommitStep::PartWritten => "part written",
            CommitStep::Written => "written",
            CommitStep::Synced => "synced",
            CommitStep::Published => "published",
            CommitStep::BlobsFreed => "blobs freed",
        }
    }
}

#[cfg(any(test, feature = "crash-points"))]
impl CompactionStep {
    pub(crate) const ALL: [CompactionStep; 7] = [
        CompactionStep::ImageSealed,
        CompactionStep::ImagePartWritten,
        CompactionStep::ImageWritten,
        CompactionStep::ImageInPlace,
        CompactionStep::LogWritten,
        CompactionStep::LogInPlace,
        CompactionStep::OldImageRemoved,
    ];
    pub(crate) fn name(self) -> &'static str {
        match self {
            CompactionStep::ImageSealed => "image sealed",
            CompactionStep::ImagePartWritten => "image part written",
            CompactionStep::ImageWritten => "image written",
            CompactionStep::ImageInPlace => "image in place",
            CompactionStep::LogWritten => "fresh log written",
            CompactionStep::LogInPlace => "fresh log in place",
            CompactionStep::OldImageRemoved => "old image removed",
        }
    }
}

/// A crash point: a step of a commit or of a compaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CrashPoint {
    Commit(CommitStep),
    Compaction(CompactionStep),
}

impl From<CommitStep> for CrashPoint {
    fn from(step: CommitStep) -> CrashPoint {
        CrashPoint::Commit(step)
    }
}

impl From<CompactionStep> for CrashPoint {
    fn from(step: CompactionStep) -> CrashPoint {
        CrashPoint::Compaction(step)
    }
}

#[cfg(any(test, feature = "crash-points"))]
impl CrashPoint {
    fn name(self) -> String {
        match self {
            CrashPoint::Commit(s) => format!("the step \"{}\" of a commit", s.name()),
            CrashPoint::Compaction(s) => format!("the step \"{}\" of a compaction", s.name()),
        }
    }
}

/// Whether the engine still takes writes, and (for tests and step 4's pilot) where it is to stop.
pub(crate) struct Seam {
    stopped: AtomicBool,
    #[cfg(any(test, feature = "crash-points"))]
    stop_after: Mutex<Option<CrashPoint>>,
}

impl Seam {
    pub fn new() -> Seam {
        Seam {
            stopped: AtomicBool::new(false),
            #[cfg(any(test, feature = "crash-points"))]
            stop_after: Mutex::new(None),
        }
    }

    /// Refused once a write has failed: memory and disk may then disagree, so nothing more is
    /// written until the store is opened again and the journal is read back.
    pub fn alive(&self) -> Result<(), Refusal> {
        if self.stopped.load(Ordering::SeqCst) {
            Err(Refusal::new(words::STOPPED, "the store stopped after a write that did not finish; open it again"))
        } else {
            Ok(())
        }
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    /// Called after each step of a commit or a compaction. Stops there when told to.
    pub fn reached(&self, step: impl Into<CrashPoint>) -> Result<(), Refusal> {
        let point = step.into();
        if self.cuts_at(point) {
            self.stop();
            #[cfg(any(test, feature = "crash-points"))]
            return Err(Refusal::new(words::STOPPED, format!("stopped after {} (a crash point)", point.name())));
        }
        self.alive()
    }

    /// True when the engine is to stop after `step`.
    pub fn cuts_at(&self, step: impl Into<CrashPoint>) -> bool {
        #[cfg(any(test, feature = "crash-points"))]
        {
            *hold(&self.stop_after) == Some(step.into())
        }
        #[cfg(not(any(test, feature = "crash-points")))]
        {
            let _ = step;
            false
        }
    }

    #[cfg(any(test, feature = "crash-points"))]
    pub fn stop_after(&self, step: impl Into<CrashPoint>) {
        *hold(&self.stop_after) = Some(step.into());
    }

    /// Drops the crash point once the call it was armed for has ended. A call that refused, or
    /// had nothing to write, never reached the step; left armed, the point would cut the NEXT
    /// call instead (the trap step 4's pilot found).
    pub fn disarm(&self) {
        #[cfg(any(test, feature = "crash-points"))]
        {
            *hold(&self.stop_after) = None;
        }
    }
}

/// The engine in memory: nothing outlives the process. Records are dropped (only their size is
/// counted, so that a caller's limit for compaction behaves as on disk); blobs are kept in a map.
/// It passes the same steps as the engines on disk, so the door works the same over all three.
pub(crate) struct MemoryEngine {
    blobs: Mutex<BTreeMap<BlobHash, Vec<u8>>>,
    log_bytes: AtomicU64,
    seam: Seam,
}

impl MemoryEngine {
    pub fn new() -> MemoryEngine {
        MemoryEngine { blobs: Mutex::new(BTreeMap::new()), log_bytes: AtomicU64::new(0), seam: Seam::new() }
    }
}

impl Engine for MemoryEngine {
    fn append(&self, _number: u64, plain: &[u8]) -> Result<(), Refusal> {
        self.seam.alive()?;
        for step in [CommitStep::Sealed, CommitStep::PartWritten, CommitStep::Written, CommitStep::Synced] {
            self.seam.reached(step)?;
        }
        self.log_bytes.fetch_add(plain.len() as u64, Ordering::SeqCst);
        Ok(())
    }
    fn compact(&self, _first_record: u64, _image: &[u8]) -> Result<(), Refusal> {
        self.seam.alive()?;
        for step in [
            CompactionStep::ImageSealed,
            CompactionStep::ImagePartWritten,
            CompactionStep::ImageWritten,
            CompactionStep::ImageInPlace,
            CompactionStep::LogWritten,
        ] {
            self.seam.reached(step)?;
        }
        self.log_bytes.store(0, Ordering::SeqCst);
        self.seam.reached(CompactionStep::LogInPlace)?;
        self.seam.reached(CompactionStep::OldImageRemoved)
    }
    fn log_bytes(&self) -> u64 {
        self.log_bytes.load(Ordering::SeqCst)
    }
    fn stage_blob(&self, hash: &BlobHash, plain: &[u8]) -> Result<(), Refusal> {
        self.seam.alive()?;
        hold(&self.blobs).insert(*hash, plain.to_vec());
        Ok(())
    }
    fn has_blob(&self, hash: &BlobHash) -> bool {
        hold(&self.blobs).contains_key(hash)
    }
    fn read_blob(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        Ok(hold(&self.blobs).get(hash).cloned())
    }
    fn remove_blob(&self, hash: &BlobHash) -> Result<(), Refusal> {
        hold(&self.blobs).remove(hash);
        Ok(())
    }
    fn sweep_blobs(&self, in_use: &dyn Fn(&BlobHash) -> bool) -> Result<(), Refusal> {
        hold(&self.blobs).retain(|h, _| in_use(h));
        Ok(())
    }
    fn seam(&self) -> &Seam {
        &self.seam
    }
    fn blob_files(&self) -> Result<Vec<BlobHash>, Refusal> {
        Ok(hold(&self.blobs).keys().copied().collect())
    }
    fn facts(&self) -> EngineFacts {
        EngineFacts { on_disk: false, image_generation: 0, free_page_bytes: None }
    }
}
