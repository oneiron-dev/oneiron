//! The storage engine behind the door: a private trait, so that another engine can replace the
//! journal without touching [`crate::Store`] or [`crate::WriteHandle`].
//!
//! Three engines implement it: the journal on disk (`crate::journal`), LMDB (`crate::lmdb`, with
//! the feature `lmdb`) and the engine in memory below. The door keeps the moment that readers
//! see and applies every change itself (`crate::state`); an engine makes a record durable, keeps
//! one sealed image of the whole state with the log of records after it, keeps large bytes, and
//! holds the crash seam of ST-2.

use crate::files::StoreFiles;
use crate::journal::paged::{Erase, Erased, Flush, Flushed, ListHead, MoveLarge, MoveTexts};
use crate::pages::packing::{LargeKept, LargeListCopy, LargeListEntry, LargeMoved, TextsMoved};
use crate::pages::cache::{Counted as PagesCounted, Memory};
use crate::pages::file::FileName;
use crate::pages::stand::{Fault, Stand};
use crate::state::over::Under;
use crate::state::{State, Unread};
use crate::files::blob_uploads::{UploadProgress, no_such_upload, upload_already_open};
use crate::{BlobHash, BlobRangeOutcome, BlobUploadFinished, ByteRange, words};
use core_base::Id;
use core_base::register::{Name, Refusal};
use core_rows::time::StepObserver;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Takes a lock. A poisoned lock still holds a whole value: every value behind one is replaced
/// in a single assignment, so a panic elsewhere cannot leave half of it written.
pub(crate) fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes a shared read lock, recovering cleanly from poison as [`hold`] does.
pub(crate) fn read_lock<T>(l: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(PoisonError::into_inner)
}

/// Takes an exclusive write lock, recovering cleanly from poison as [`hold`] does.
pub(crate) fn write_lock<T>(l: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(PoisonError::into_inner)
}

/// Where a journal record's bytes are accounted against `store.room_bytes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Room {
    /// An ordinary write: refused with `store.no_room` if it would enter the room kept back.
    Ordinary,
    /// An erase, the Gate's sweep commits before compaction, or waiting read receipts: taken from
    /// the room kept back and never refused for ordinary room.
    Reserve,
}

// TRIAL[store-18]: the trait covers durability only (records, one image, blobs); reads never reach the engine, so LMDB fits as a sealed log, not as the store of rows it is built to be.
pub(crate) trait Engine: Send + Sync {
    /// Makes one record durable as record `number` of this store. After a crash the record is
    /// there whole or not at all.
    fn append(&self, number: u64, plain: &[u8]) -> Result<(), Refusal>;
    /// [`Engine::append`] for the call whose step profile `steps` is: an engine whose record reaches the disk by one
    /// sync of its own reads where that sync begins and where it returns. One that does not (in memory, LMDB) reads
    /// nothing, and the call's chain breaks off there.
    fn append_stepped(
        &self,
        number: u64,
        plain: &[u8],
        steps: Option<&core_rows::time::StepHandle>,
    ) -> Result<(), Refusal> {
        let _ = steps;
        self.append(number, plain)
    }
    /// [`Engine::append_stepped`] with the caller's word on whether the record may draw from the
    /// room kept back for erases and waiting reads ([`Room::Reserve`]).
    fn append_with_room(
        &self,
        number: u64,
        plain: &[u8],
        steps: Option<&core_rows::time::StepHandle>,
        room: Room,
    ) -> Result<(), Refusal> {
        let _ = room;
        self.append_stepped(number, plain, steps)
    }
    /// Checks whether an ordinary record of `asked` bytes fits within the store's room without
    /// touching the reserve.
    fn check_room(&self, asked: u64) -> Result<(), Refusal> {
        let _ = asked;
        Ok(())
    }
    /// Keeps the whole state `image` as the store's one image, and
    /// starts a fresh log after it whose first record will be `first_record`. Interrupted at any
    /// step, the store opens to the image and log before it or to the ones after it, never a mix.
    /// Gives the bytes of the image as kept ([`ImageWritten::kept_bytes`]).
    fn compact(&self, first_record: u64, image: &State) -> Result<u64, Refusal>;
    /// Whether each record and each image written from here on is compressed before it is sealed (the Setting
    /// `store.compression`, which the Gate reads). An engine starts without; one that keeps no compressed form (in
    /// memory, LMDB) goes on without, and says so in [`Engine::keeps_compressed`].
    fn keep_compressed(&self, on: bool) {
        let _ = on;
    }
    fn keeps_compressed(&self) -> bool {
        false
    }
    /// True when this engine stands a moment on files of pages (the journal): a compaction then writes one new file
    /// with what changed since the last ([`Engine::flush`]), on the writer's thread or beside it, and an erase writes
    /// files again without the older versions ([`Engine::erase`]). An engine that says false keeps the whole moment
    /// in memory and one image of it ([`Engine::compact`]).
    fn keeps_pages(&self) -> bool {
        false
    }
    /// One compaction of an engine that keeps pages.
    fn flush(&self, job: Flush<'_>) -> Result<Flushed, Refusal> {
        let _ = job;
        Err(Refusal::new(words::STOPPED, "this engine keeps no files of pages".to_string()))
    }
    /// The files that hold an older version of a slot changed since a commit, each written again without them.
    fn erase(&self, job: Erase<'_>) -> Result<Erased, Refusal> {
        let _ = job;
        Err(Refusal::new(words::STOPPED, "this engine keeps no files of pages".to_string()))
    }
    /// A name for a file of pages, when the caller of a compaction handed in no source of names.
    fn fresh_name(&self) -> Option<FileName> {
        None
    }
    /// How the large bytes `hash` are kept: their copies, each a packing at a place, in the order a read takes
    /// them. `None` when the engine keeps none of them, and for an engine that keeps no copies of its own to move
    /// (in memory, LMDB): nothing of such a store moves.
    fn large_kept(&self, hash: &BlobHash) -> Option<LargeKept> {
        let _ = hash;
        None
    }
    /// True once the head of the engine's journal names a list of files: only then a large file moves.
    fn lists_files(&self) -> bool {
        false
    }
    /// The one way to move a large file: every copy of the new pairs written, read back and hashed, switched in
    /// the list, then the old bytes removed.
    fn move_large(&self, job: MoveLarge<'_>) -> Result<LargeMoved, Refusal> {
        let _ = job;
        Err(Refusal::new(words::STOPPED, "this engine keeps no files of pages".to_string()))
    }
    /// Moves bodies between their pages and files packed as the pairs say. A cold unit can span
    /// several segments; one journal switch publishes all their copies together.
    fn move_texts(&self, job: MoveTexts<'_>) -> Result<(Arc<Stand>, TextsMoved), Refusal> {
        let _ = job;
        Err(Refusal::new(words::STOPPED, "this engine keeps no files of pages".to_string()))
    }
    /// The moment reads are read at from here on, as whoever drives the store tells it: a copy read good is marked
    /// with it. The store reads no clock; an engine that keeps no copies takes no note.
    fn reads_at(&self, at: u64) {
        let _ = at;
    }
    /// True while a copy was read good later than the list's head says: a batch of marks is due.
    fn good_reads_wait(&self) -> bool {
        false
    }
    /// Writes the batch of last good reads into the list's head, by one switch of it. True when a head was written.
    fn keep_good_reads(&self) -> Result<bool, Refusal> {
        Ok(false)
    }
    /// The files of bodies the list in memory names now, for proofs that check it against the disk's head.
    fn text_list_in_memory(&self) -> Option<Vec<LargeListCopy>> {
        None
    }
    /// The files of bodies the journal's head on the disk names now.
    fn text_list_on_disk(&self) -> Result<Option<Vec<LargeListCopy>>, Refusal> {
        Ok(None)
    }
    /// The one number of memory: no more than this is held of the files of pages.
    fn hold_under(&self, memory: Memory) {
        let _ = memory;
    }
    /// The most bytes the engine's records and files may take at their place; `None`: the disk's own end.
    fn keep_within(&self, room: Option<u64>) {
        let _ = room;
    }
    /// What is held of the files of pages now, and what was done, by part; `None` for an engine that keeps none.
    fn pages_counted(&self) -> Option<PagesCounted> {
        None
    }
    /// The image a build of before format 8 wrote, for the proofs of the carrying over.
    #[cfg(test)]
    fn image_of_before(&self, first_record: u64, image: &State) -> Result<u64, Refusal> {
        let _ = (first_record, image);
        Err(Refusal::new(words::STOPPED, "this engine never wrote such an image".to_string()))
    }
    /// True when a plain read's commit may wait here for the next record that must be durable, and go to the disk
    /// in one frame with it (the journal). An engine that says false (in memory, LMDB) commits every change at once.
    fn groups(&self) -> bool {
        false
    }
    /// On the writer's thread, at the moment a compaction beside it will hold: every record appended from here is
    /// kept for the fresh log as well, so the cut carries it after the new head.
    fn begin_image(&self) -> Result<(), Refusal> {
        Err(Refusal::new(words::STOPPED, "this engine compacts only whole".to_string()))
    }
    /// An image begun and not cut (a failed step): the records kept for the fresh log are dropped.
    fn drop_image(&self) {}
    /// The bytes of the records kept after the last image: what an open replays one by one.
    fn log_bytes(&self) -> u64;
    /// Rewrites the engine's own file without its free pages, when it keeps such pages (LMDB,
    /// store-23). True when it did; the journal and the engine in memory keep none.
    fn copy_compact(&self) -> Result<bool, Refusal> {
        Ok(false)
    }
    /// Keeps large bytes under their hash, before the commit that uses them.
    fn stage_blob(&self, hash: &BlobHash, plain: &[u8]) -> Result<(), Refusal>;
    /// Opens an upload: large bytes that come a piece at a time, kept under their hash at its end.
    fn begin_blob_upload(&self, upload_id: Id, now_ms: u64) -> Result<(), Refusal>;
    /// Takes the next piece of an upload, which must begin at `offset`; gives the offset after it.
    fn append_blob_upload(
        &self,
        upload_id: Id,
        offset: u64,
        chunk: &[u8],
        now_ms: u64,
    ) -> Result<u64, Refusal>;
    /// Where the upload stands; `None` when it is not open.
    fn blob_upload_offset(&self, upload_id: Id) -> Option<u64>;
    /// Ends the upload and keeps its bytes as [`Engine::stage_blob`] does, unless they are kept already.
    fn finish_blob_upload(&self, upload_id: Id) -> Result<BlobUploadFinished, Refusal>;
    /// Ends the upload and drops its bytes; false when it is not open.
    fn cancel_blob_upload(&self, upload_id: Id) -> Result<bool, Refusal>;
    /// Cancels each upload nobody asked for in the last `ttl_ms`, and gives how many.
    fn sweep_blob_uploads(&self, now_ms: u64, ttl_ms: u64) -> Result<usize, Refusal>;
    /// Cancels every upload: the store closes.
    fn cancel_all_blob_uploads(&self);
    fn has_blob(&self, hash: &BlobHash) -> bool;
    fn read_blob(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal>;
    fn blob_len(&self, hash: &BlobHash) -> Result<Option<u64>, Refusal> {
        Ok(self.read_blob(hash)?.map(|bytes| bytes.len() as u64))
    }
    fn read_blob_range(
        &self,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<BlobRangeOutcome, Refusal> {
        Ok(BlobRangeOutcome::from_plain(self.read_blob(hash)?, range))
    }
    /// True when the engine lists `hash` in the head's list of large files.
    fn lists_large(&self, hash: &BlobHash) -> bool {
        let _ = hash;
        false
    }
    /// True when the engine may still keep bytes of `hash` (staged, or named by the head's list).
    fn may_keep_blob(&self, hash: &BlobHash) -> bool {
        self.has_blob(hash) || self.lists_large(hash)
    }
    /// Removes the bytes of a blob no row uses (after the commit that dropped the last use).
    fn remove_blob(&self, hash: &BlobHash) -> Result<(), Refusal>;
    /// Removes several unused blobs together: on the journal, one head switch drops all listed ones
    /// before their copies go.
    fn remove_blobs(&self, hashes: &[BlobHash]) -> Result<(), Refusal> {
        for hash in hashes {
            self.remove_blob(hash)?;
        }
        Ok(())
    }
    /// The list of large files held in memory now, for proofs that check it against the disk's head.
    fn large_list_in_memory(&self) -> Option<Vec<LargeListEntry>> {
        None
    }
    /// The list of large files named by the journal's head on the disk now.
    fn large_list_on_disk(&self) -> Result<Option<Vec<LargeListEntry>>, Refusal> {
        Ok(None)
    }
    /// At open: removes every blob that no row uses (staged for a commit that never landed, or
    /// freed by a commit that stopped before it removed the file). Stops before deleting anything
    /// if any use count cannot be read.
    fn sweep_blobs(
        &self,
        in_use: &dyn Fn(&BlobHash) -> Result<bool, Refusal>,
    ) -> Result<(), Refusal>;
    fn seam(&self) -> &Seam;
    /// The hashes of every blob whose bytes this engine keeps now, used or not (fourth pass).
    fn blob_files(&self) -> Result<Vec<BlobHash>, Refusal>;
    /// What this engine keeps beside the moment that may hold bytes the moment no longer has.
    fn facts(&self) -> EngineFacts;
    /// LMDB only: configured maximum concurrent read transactions.
    #[cfg(feature = "lmdb")]
    fn lmdb_max_readers(&self) -> Option<u32> {
        None
    }
    /// LMDB only: reader slots used, as reported by `MDB_envinfo`.
    #[cfg(feature = "lmdb")]
    fn lmdb_active_readers(&self) -> Option<u32> {
        None
    }
    /// LMDB only: opens a concurrent read-only transaction (`RoTxn`), reads and unseals
    /// record `number` without blocking other readers or a single concurrent writer.
    #[cfg(feature = "lmdb")]
    fn lmdb_read_record(&self, _number: u64) -> Result<Option<Vec<u8>>, Refusal> {
        Ok(None)
    }
}

/// What an engine says of its own files, for [`crate::Store::old_carriers`] (fourth pass).
#[derive(Clone, Copy, Debug)]
pub(crate) struct EngineFacts {
    /// False for the engine in memory: nothing it keeps outlives the process.
    pub on_disk: bool,
    /// The generation of the image the log follows (0: no image yet).
    pub image_generation: u64,
    /// How many files of pages the moment stands on (0: none, or an engine that keeps none).
    pub pages: u64,
    /// True while one of those files may hold a version of a slot that a newer file has again or marks as gone.
    pub superseded: bool,
    /// LMDB only: the bytes of its file that are not in use by its trees (free pages, which keep
    /// what they held until LMDB reuses them).
    pub free_page_bytes: Option<u64>,
}

/// What an engine on disk gives the door at open.
pub(crate) struct Opened {
    /// The moment on the disk: the image's (when a compaction made one), then every record after it applied to it.
    pub state: State,
    /// The bytes of the image as kept ([`ImageWritten::kept_bytes`]; 0: no image).
    pub image_bytes: u64,
    /// The number the next record gets.
    pub next_record: u64,
    /// The words of a vault of before the lists held them were packed as it was read: what is on the disk is many times
    /// what a new image would hold, and every open reads it again until one is written.
    pub image_due: bool,
}

/// The moment of an open while it is read: its image first, a part at a time, then its records, one at a time. What was
/// read is let go before the next is, so an open holds little beside the moment it makes.
pub(crate) struct Opening<'s> {
    state: State,
    /// The step profile's observer, when the host's is on.
    steps: Option<&'s StepObserver>,
    records: u64,
    record_bytes: u64,
    /// The moment was read from the one image of a folder of before: its first compaction carries it over.
    carried: bool,
}

impl<'s> Opening<'s> {
    pub fn new(steps: Option<&'s StepObserver>) -> Opening<'s> {
        Opening { state: State::default(), steps, records: 0, record_bytes: 0, carried: false }
    }

    /// The image `generation` as `plain` gives it, to its last byte. A moment read before it is dropped.
    pub fn image(&mut self, generation: u64, plain: &mut dyn Read) -> Result<(), Refusal> {
        phase(self.steps, "store_image");
        self.state = State::default();
        let mut plain = Counted { from: plain, bytes: 0 };
        self.state = State::read_image(&mut plain).map_err(|why| damaged_image(generation, why))?;
        phase_count(self.steps, "image_bytes", plain.bytes);
        phase(self.steps, "store_index");
        let State { rows, kinds, .. } = &mut self.state;
        rows.settle(kinds.as_deref());
        Ok(())
    }

    /// The moment read so far stands on files of pages from here: on `stand`, which names none for a new store and
    /// for a folder of before. `carried`: it was read from the one image of such a folder.
    pub fn on_files(&mut self, stand: Stand, carried: bool) {
        let under = Under { written: None, stand: Arc::new(stand), fault: Fault::default() };
        self.state.set_under(Some(Arc::new(under)));
        self.carried = carried;
    }

    /// The moment the head of a journal of format 8 names: what it says itself (the commit, the cursors, the table
    /// of kinds), standing on the files of `stand`, and the words read whole from their own file. No page of rows
    /// is read but those of the word tables kept as rows, which a vault of today has none of.
    pub fn list(&mut self, head: &ListHead, stand: Stand) -> Result<(), Refusal> {
        phase(self.steps, "store_image");
        let mut state = State {
            seq: head.seq,
            pruned_through: head.pruned_through,
            ..State::default()
        };
        state.cursors = head.cursors.iter().cloned().collect::<BTreeMap<_, _>>().into();
        let by_name = |kind: crate::kinds::KindDecl| (kind.name.clone(), kind);
        let kinds = head.kinds()?;
        state.kinds = kinds.map(|kinds| Arc::new(kinds.into_iter().map(by_name).collect()));
        let named = |(index, table): &(String, String)| {
            Some((Name::parse(index).ok()?, Name::parse(table).ok()?))
        };
        state.pending = Arc::new(head.indexes.iter().filter_map(named).collect());
        self.state = state;
        self.on_files(stand, false);
        phase(self.steps, "store_index");
        self.state.rows.read_words().map_err(|unread| unread.to_a_writer())
    }

    /// The next record, numbered `number`.
    pub fn record(&mut self, number: u64, plain: &[u8]) -> Result<(), Refusal> {
        if self.records == 0 {
            phase(self.steps, "store_journal");
        }
        self.records += 1;
        self.record_bytes += plain.len() as u64;
        self.state = std::mem::take(&mut self.state).replay(plain, number)?;
        Ok(())
    }

    /// Everything is read: the store's moment, given to the engine's open. Refused when a read of the files of pages
    /// failed on the way: a record applied on a row that could not be read made a moment that is not the store's.
    pub fn end(mut self, image_bytes: u64, next_record: u64) -> Result<Opened, Refusal> {
        // A vault of before the lists held the words: its postings are packed, and the next image holds none.
        let State { rows, kinds, .. } = &mut self.state;
        let image_due = rows.pack_lists(kinds.as_deref()) || self.carried;
        phase_count(self.steps, "journal_records", self.records);
        phase_count(self.steps, "journal_bytes", self.record_bytes);
        match self.state.lower.fault() {
            Some(unread) => Err(unread.to_a_writer()),
            None => Ok(Opened { state: self.state, image_bytes, next_record, image_due }),
        }
    }
}

/// A phase of the open begins, told to the step profile when the host's is on.
pub(crate) fn phase(steps: Option<&StepObserver>, name: &'static str) {
    if let Some(steps) = steps {
        steps.phase(name);
    }
}

fn phase_count(steps: Option<&StepObserver>, name: &'static str, n: u64) {
    if let Some(steps) = steps {
        steps.phase_count(name, n);
    }
}

fn damaged_image(generation: u64, why: Unread) -> Refusal {
    let why = match why {
        Unread::Stream(e) => format!("does not open, or does not decompress to what it names ({e})"),
        Unread::Form(why) => format!("cannot be read ({why})"),
        Unread::Feed => "holds a feed that does not fit its commit number".into(),
    };
    Refusal::new(words::DAMAGED, format!("the image {generation} of the store {why}"))
}

/// A stream with the count of the bytes it gave.
pub(crate) struct Counted<R> {
    pub from: R,
    pub bytes: u64,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(out)?;
        self.bytes += n as u64;
        Ok(n)
    }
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
pub enum CommitStep {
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

/// The steps of one compaction, in order: each a crash point like a commit's. They are named for the one image the
/// engine in memory and LMDB keep. On the journal "the image" is what the compaction writes: one new file of pages
/// with what changed since the last (and the files of the index entries and of the words beside it), and "the old
/// image" is what the new list no longer names (files taken along into the new one, the old file of the words, the
/// one image of a folder of before that this compaction carries over).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompactionStep {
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

impl CommitStep {
    pub const ALL: [CommitStep; 7] = [
        CommitStep::Checked,
        CommitStep::Sealed,
        CommitStep::PartWritten,
        CommitStep::Written,
        CommitStep::Synced,
        CommitStep::Published,
        CommitStep::BlobsFreed,
    ];
    pub fn name(self) -> &'static str {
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

impl CompactionStep {
    pub const ALL: [CompactionStep; 7] = [
        CompactionStep::ImageSealed,
        CompactionStep::ImagePartWritten,
        CompactionStep::ImageWritten,
        CompactionStep::ImageInPlace,
        CompactionStep::LogWritten,
        CompactionStep::LogInPlace,
        CompactionStep::OldImageRemoved,
    ];
    pub fn name(self) -> &'static str {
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

/// A named step of a commit or of a compaction (ST-2). After each, the engine tells the store's
/// files ([`StoreFiles::step_done`]); a refusal there stops the store after that step, as if the
/// process died there. A proof cuts a commit or a compaction this way, with no build flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreStep {
    Commit(CommitStep),
    Compaction(CompactionStep),
}

impl From<CommitStep> for StoreStep {
    fn from(step: CommitStep) -> StoreStep {
        StoreStep::Commit(step)
    }
}

impl From<CompactionStep> for StoreStep {
    fn from(step: CompactionStep) -> StoreStep {
        StoreStep::Compaction(step)
    }
}

impl StoreStep {
    pub fn name(self) -> String {
        match self {
            StoreStep::Commit(s) => format!("the step \"{}\" of a commit", s.name()),
            StoreStep::Compaction(s) => format!("the step \"{}\" of a compaction", s.name()),
        }
    }
}

/// Whether the engine still takes writes, and the store's files it tells of each step.
pub(crate) struct Seam {
    stopped: AtomicBool,
    /// Opened as a reader beside the writer that holds the lock: every write is refused.
    reads_only: AtomicBool,
    /// The files handed in at open; `None` for the engine in memory.
    files: Option<Arc<dyn StoreFiles>>,
}

impl Seam {
    pub fn new(files: Option<Arc<dyn StoreFiles>>) -> Seam {
        Seam { stopped: AtomicBool::new(false), reads_only: AtomicBool::new(false), files }
    }

    /// The files handed in at open.
    pub fn files(&self) -> Option<&Arc<dyn StoreFiles>> {
        self.files.as_ref()
    }

    /// Refused once a write has failed: memory and disk may then disagree, so nothing more is
    /// written until the store is opened again and the journal is read back.
    pub fn alive(&self) -> Result<(), Refusal> {
        if self.reads_only() {
            return Err(Refusal::new(
                words::WRITER_LOCKED,
                "this store was opened as a reader beside the writer that holds the lock; it writes nothing",
            ));
        }
        if self.stopped.load(Ordering::SeqCst) {
            Err(Refusal::new(words::STOPPED, "the store stopped after a write that did not finish; open it again"))
        } else {
            Ok(())
        }
    }

    /// Marks the engine as a reader beside the writer: [`Seam::alive`] refuses every write.
    pub fn read_only(&self) {
        self.reads_only.store(true, Ordering::SeqCst);
    }

    pub fn reads_only(&self) -> bool {
        self.reads_only.load(Ordering::SeqCst)
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    /// Called after each step of a commit or a compaction: tells the files, and stops there when
    /// they refuse it.
    pub fn reached(&self, step: impl Into<StoreStep>) -> Result<(), Refusal> {
        let step = step.into();
        if let Some(files) = &self.files
            && files.step_done(step).is_err()
        {
            self.stop();
            return Err(Refusal::new(words::STOPPED, format!("stopped after {} (the store's files refused it)", step.name())));
        }
        self.alive()
    }

    /// Tells the files that the call that commits or compacts has ended, by any path.
    pub fn call_ended(&self) {
        if let Some(files) = &self.files {
            files.call_ended();
        }
    }
}

/// The engine in memory: nothing outlives the process. Records are dropped (only their size is
/// counted, so that a caller's limit for compaction behaves as on disk); blobs are kept in a map.
/// It passes the same steps as the engines on disk, so the door works the same over all three.
pub(crate) struct MemoryEngine {
    blobs: Mutex<BTreeMap<BlobHash, Vec<u8>>>,
    /// The uploads open now, each with its bytes so far.
    uploads: Mutex<BTreeMap<Id, (UploadProgress, Vec<u8>)>>,
    log_bytes: AtomicU64,
    seam: Seam,
}

impl MemoryEngine {
    pub fn new() -> MemoryEngine {
        MemoryEngine { blobs: Mutex::new(BTreeMap::new()), uploads: Mutex::default(), log_bytes: AtomicU64::new(0), seam: Seam::new(None) }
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
    fn compact(&self, _first_record: u64, image: &State) -> Result<u64, Refusal> {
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
        self.seam.reached(CompactionStep::OldImageRemoved)?;
        Ok(image.image_len() as u64)
    }
    fn log_bytes(&self) -> u64 {
        self.log_bytes.load(Ordering::SeqCst)
    }
    fn stage_blob(&self, hash: &BlobHash, plain: &[u8]) -> Result<(), Refusal> {
        self.seam.alive()?;
        hold(&self.blobs).insert(*hash, plain.to_vec());
        Ok(())
    }
    fn begin_blob_upload(&self, upload_id: Id, now_ms: u64) -> Result<(), Refusal> {
        self.seam.alive()?;
        let mut uploads = hold(&self.uploads);
        if uploads.contains_key(&upload_id) {
            return Err(upload_already_open());
        }
        uploads.insert(upload_id, (UploadProgress::new(now_ms), Vec::new()));
        Ok(())
    }
    fn append_blob_upload(&self, upload_id: Id, offset: u64, chunk: &[u8], now_ms: u64) -> Result<u64, Refusal> {
        self.seam.alive()?;
        let mut uploads = hold(&self.uploads);
        let (progress, bytes) = uploads.get_mut(&upload_id).ok_or_else(no_such_upload)?;
        progress.check_offset(offset)?;
        bytes.extend_from_slice(chunk);
        Ok(progress.take(chunk, now_ms))
    }
    fn blob_upload_offset(&self, upload_id: Id) -> Option<u64> {
        hold(&self.uploads).get(&upload_id).map(|(progress, _)| progress.offset())
    }
    fn finish_blob_upload(&self, upload_id: Id) -> Result<BlobUploadFinished, Refusal> {
        self.seam.alive()?;
        let (progress, bytes) = hold(&self.uploads).remove(&upload_id).ok_or_else(no_such_upload)?;
        let done = progress.finish();
        hold(&self.blobs).entry(done.hash).or_insert(bytes);
        Ok(done)
    }
    fn cancel_blob_upload(&self, upload_id: Id) -> Result<bool, Refusal> {
        Ok(hold(&self.uploads).remove(&upload_id).is_some())
    }
    fn sweep_blob_uploads(&self, now_ms: u64, ttl_ms: u64) -> Result<usize, Refusal> {
        Ok(hold(&self.uploads).extract_if(.., |_, (progress, _)| progress.expired(now_ms, ttl_ms)).count())
    }
    fn cancel_all_blob_uploads(&self) {
        hold(&self.uploads).clear();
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
    fn sweep_blobs(&self, in_use: &dyn Fn(&BlobHash) -> Result<bool, Refusal>) -> Result<(), Refusal> {
        let mut blobs = hold(&self.blobs);
        let mut remove = Vec::new();
        for h in blobs.keys() {
            if !in_use(h)? {
                remove.push(*h);
            }
        }
        for h in remove {
            blobs.remove(&h);
        }
        Ok(())
    }
    fn seam(&self) -> &Seam {
        &self.seam
    }
    fn blob_files(&self) -> Result<Vec<BlobHash>, Refusal> {
        Ok(hold(&self.blobs).keys().copied().collect())
    }
    fn facts(&self) -> EngineFacts {
        EngineFacts { on_disk: false, image_generation: 0, pages: 0, superseded: false, free_page_bytes: None }
    }
}
