//! The second engine on disk, with the feature `lmdb`: LMDB through `heed` 0.20, behind the same
//! private trait as the journal, to show that the door hides the engine.
//!
//! The folder holds the same writer lock, format stamp (with this engine's own line) and large
//! bytes as the journal's (`crate::files`). In place of the journal and the image files it holds
//! one LMDB environment, `oneiron.lmdb/`, with two databases:
//! - `records`: the record's number (u64, big-endian, so key order is commit order) to the
//!   record sealed with the file key under that number, as in the journal;
//! - `meta`: `head` to the log head sealed as piece 0 (it proves the key and names the image);
//!   `image` to the image sealed under its generation's number.
//!
//! A commit is one LMDB write transaction, durable when it commits (LMDB flushes on commit). A
//! compaction is one write transaction too: the new image, the new head and the removal of every
//! record before it land together or not at all, so LMDB needs no switch by rename.
//!
//! What a caller can notice against the journal (NOTES.md, "Second pass"): a record is landed
//! only once its transaction committed (the journal's "written, not flushed" already counts as
//! landed after a restart of the process); the map has a fixed size, and a commit past it is
//! refused with `store.io` while the store goes on; the file does not shrink after a compaction
//! (LMDB keeps the freed pages for reuse).

use crate::state::State;
use crate::engine::{
    CommitStep, CompactionStep, Counted, Engine, EngineFacts, LogHead, Opened, Opening, Seam,
    image_piece, read_lock, write_lock,
};
use crate::files::{BlobFiles, StoreFiles, WriterLock, check_format_stamp, check_stamp_text, io};
use crate::{BlobHash, BlobRangeOutcome, BlobUploadFinished, ByteRange, words};
use core_base::Id;
use core_base::register::Refusal;
use core_secret::FileKey;
use heed::types::Bytes;
use heed::{Database, Env, EnvOpenOptions, MdbError};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

/// This engine's line of the format stamp (ST-4): a journal store is refused by it, and the other
/// way round. Version 4: records and the image in the stored form, and the feed of card T8.
pub(crate) const ENGINE_FORMAT: &str = "core-store lmdb 4";
pub(crate) const LMDB_FOLDER: &str = "oneiron.lmdb";
/// The size of the map: the most the environment can hold (1 GiB; the file grows only as pages
/// are used).
pub(crate) const MAP_SIZE: usize = 1 << 30;
/// Default number of concurrent LMDB reader slots.
pub const DEFAULT_LMDB_MAX_READERS: u32 = 512;
/// Floor matching LMDB's built-in default so options never shrink the reader table below 126.
const MIN_LMDB_MAX_READERS: u32 = 126;
const HEAD_KEY: &[u8] = b"head";
const IMAGE_KEY: &[u8] = b"image";

/// Options for opening an LMDB-backed store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LmdbOptions {
    /// Maximum concurrent LMDB read transactions (`EnvOpenOptions::max_readers`).
    /// Values below 126 are clamped up to 126.
    pub max_readers: u32,
}

impl Default for LmdbOptions {
    fn default() -> Self {
        Self {
            max_readers: DEFAULT_LMDB_MAX_READERS,
        }
    }
}

impl LmdbOptions {
    /// Creates LMDB options sized for `max_readers` concurrent read transactions (clamped >= 126).
    pub fn with_max_readers(max_readers: u32) -> Self {
        Self {
            max_readers: max_readers.max(MIN_LMDB_MAX_READERS),
        }
    }
}

fn lmdb(what: &str, e: heed::Error) -> Refusal {
    match e {
        heed::Error::Io(e) => io(what, e),
        heed::Error::Mdb(MdbError::MapFull) => {
            Refusal::new(words::IO, format!("could not {what}: the LMDB map of {MAP_SIZE} bytes is full"))
        }
        heed::Error::Mdb(MdbError::ReadersFull) => Refusal::new(
            words::IO,
            format!(
                "could not {what}: the LMDB reader table is full \
                 (increase LmdbOptions::max_readers)"
            ),
        ),
        other => Refusal::new(words::IO, format!("could not {what}: {other}")),
    }
}

fn stopped() -> Refusal {
    Refusal::new(words::STOPPED, "the LMDB file was not opened again after its copy; open the store again")
}

/// The refusal of a second writer by this engine. It has no open beside another writer (its map
/// is sound only under its own lock), so its refusal does not name the Setting that lets a second
/// writer of the journal engine through.
fn second_writer(refusal: Refusal) -> Refusal {
    if refusal.word != words::WRITER_LOCKED {
        return refusal;
    }
    let why = "the writer lock of this store is held, by another process or another open store; \
               the LMDB engine does not open beside another writer";
    Refusal::new(words::WRITER_LOCKED, why)
}

/// Removes the folder of a copy before a new copy is written into it. Only "not there" is no
/// error: a copy written into a folder that still holds an old copy's keys would keep them.
fn clear_copy_folder(copy: &Path) -> Result<(), Refusal> {
    match fs::remove_dir_all(copy) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io("clear the folder of the LMDB copy", e)),
        _ => Ok(()),
    }
}

fn damaged(why: impl Into<String>) -> Refusal {
    Refusal::new(words::DAMAGED, why.into())
}

/// Opens the environment with the default reader table ([`DEFAULT_LMDB_MAX_READERS`]).
pub(crate) fn open_env(path: &Path) -> Result<Env, Refusal> {
    open_env_with_readers(path, DEFAULT_LMDB_MAX_READERS)
}

/// Opens the environment with `max_readers` concurrent reader slots: the one place of this crate
/// that needs `unsafe`.
// TRIAL[store-17]: heed 0.20 opens an environment only inside `unsafe` (a memory map whose file another writer could change); the builders' rule says no unsafe.
#[allow(unsafe_code)]
pub(crate) fn open_env_with_readers(path: &Path, max_readers: u32) -> Result<Env, Refusal> {
    let mut options = EnvOpenOptions::new();
    options
        .map_size(MAP_SIZE)
        .max_dbs(2)
        .max_readers(max_readers.max(MIN_LMDB_MAX_READERS));
    // SAFETY: heed's condition is that no one changes the map's file under it. The engine takes
    // the OS lock of this very folder itself (`LmdbEngine::map_lock`, a `WriterLock` on
    // `oneiron.lmdb/`) before this call and holds it for the whole life of the environment (it
    // closes the environment, `OwnedEnv`, before the lock goes), whatever lock the store's files
    // handed in; so no other open store maps the file to write or replaces it by a copy. The
    // folder of a copy (`COPY_FOLDER`) lies inside that folder, under the same lock. LMDB's own
    // lock file orders its readers.
    let env = unsafe { options.open(path) }.map_err(|e| lmdb("open the LMDB environment", e))?;
    // Reclaim any stale reader-table slots left by crashed processes before readers begin.
    let _ = env.clear_stale_readers();
    Ok(env)
}

/// The environment of one open store, closed when this is dropped.
///
/// heed 0.20 keeps a clone of every environment it opened in a table of the process and closes
/// one only after `Env::prepare_for_closing`. Without that call an environment outlives its
/// store for the life of the process: its files stay open and mapped, it keeps one of the
/// process's 1,024 thread keys (LMDB's open fails with EAGAIN at the 1,024th store), and a
/// folder erased and made again is opened to the cached environment of the deleted files, so
/// the erased rows come back (the pilot's finding PF-2, third pass).
pub(crate) struct OwnedEnv(pub(crate) Env);

impl Drop for OwnedEnv {
    fn drop(&mut self) {
        // Takes heed's clone out of its table; the clone in this value, dropped right after
        // this body, is then the last one, and its drop closes the environment.
        let _closing = self.0.clone().prepare_for_closing();
    }
}

impl std::ops::Deref for OwnedEnv {
    type Target = Env;
    fn deref(&self) -> &Env {
        &self.0
    }
}

/// The environment of an open store and its two trees.
pub(crate) struct LmdbFile {
    env: OwnedEnv,
    records: Database<Bytes, Bytes>,
    meta: Database<Bytes, Bytes>,
}

/// The folder, inside the LMDB folder and so under the Store's own lock on it, where the copy
/// without free pages is written before its file takes the place of the old one; one left by a
/// stop is removed at open.
const COPY_FOLDER: &str = "copy";

/// Writes every record, the head and the image of `from` into a new environment in the folder
/// `to`, in one durable transaction: a file written once holds no free page. It runs on the
/// caller's thread. LMDB's own copy with compaction starts a writer thread of its own, and
/// nothing below the host starts one (the third rule of the architecture).
fn copy_without_free_pages(from: &LmdbFile, to: &Path) -> Result<(), Refusal> {
    fs::create_dir_all(to).map_err(|e| io("make the folder of the LMDB copy", e))?;
    let env = open_env(to)?;
    let copied = (|| {
        let reading = from.env.read_txn().map_err(|e| lmdb("read the LMDB file to copy it", e))?;
        let mut txn = env.write_txn().map_err(|e| lmdb("begin the LMDB copy", e))?;
        for (name, tree) in [("records", &from.records), ("meta", &from.meta)] {
            let new: Database<Bytes, Bytes> =
                env.create_database(&mut txn, Some(name)).map_err(|e| lmdb("make a tree of the LMDB copy", e))?;
            for item in tree.iter(&reading).map_err(|e| lmdb("read the LMDB file to copy it", e))? {
                let (key, value) = item.map_err(|e| lmdb("read the LMDB file to copy it", e))?;
                new.put(&mut txn, key, value).map_err(|e| lmdb("write the LMDB copy", e))?;
            }
        }
        txn.commit().map_err(|e| lmdb("commit the LMDB copy", e))
    })();
    env.prepare_for_closing().wait();
    copied
}

/// Opens the environment of `env_path` again with its two trees (after a copy with compaction).
fn reopen(env_path: &Path, max_readers: u32) -> Result<LmdbFile, Refusal> {
    let env = OwnedEnv(open_env_with_readers(env_path, max_readers)?);
    let mut txn = env.write_txn().map_err(|e| lmdb("begin a transaction", e))?;
    let records = env.create_database(&mut txn, Some("records")).map_err(|e| lmdb("open the records", e))?;
    let meta = env.create_database(&mut txn, Some("meta")).map_err(|e| lmdb("open the head", e))?;
    txn.commit().map_err(|e| lmdb("open the trees", e))?;
    Ok(LmdbFile { env, records, meta })
}

// TRIAL[store-19]: sealing with the file key fits LMDB only as sealed values under plain record numbers; rows as LMDB keys would be plain on disk or lose their order, and FileKey binds only a u64.
pub(crate) struct LmdbEngine {
    /// Declared first, so dropped first: the environment is closed before the writer lock goes.
    /// `None` only while a copy with compaction replaces the file, or after it failed (stopped).
    ///
    /// Shared read lock allows concurrent LMDB `RoTxn` reads to run in parallel beside the single
    /// writer's `RwTxn` (LMDB's native MVCC model). Only `copy_compact` takes the exclusive write
    /// lock so active readers finish before the environment is closed and swapped.
    file: RwLock<Option<LmdbFile>>,
    folder: std::path::PathBuf,
    key: Arc<FileKey>,
    head: RwLock<LogHead>,
    max_readers: u32,
    log_bytes: AtomicU64,
    blobs: BlobFiles,
    seam: Seam,
    /// The Store's own OS lock on the LMDB folder: the memory map is sound only under exclusive
    /// access, so the engine does not take that from the files value (whose lock may exclude
    /// nobody). Dropped after `file`.
    _map_lock: WriterLock,
    /// The lock of the store's files (the stamp and the large bytes go through them).
    _lock: Box<dyn Send + Sync>,
}

impl LmdbEngine {
    /// Opens (or makes) the store in `folder` with explicit [`LmdbOptions`].
    pub fn open_with_options(
        files: Arc<dyn StoreFiles>,
        key: Arc<FileKey>,
        format_stamp: &str,
        options: LmdbOptions,
    ) -> Result<(LmdbEngine, Opened), Refusal> {
        check_stamp_text(format_stamp)?;
        let max_readers = options.max_readers;
        let folder = files
            .folder()
            .ok_or_else(|| Refusal::new(words::IO, "the LMDB engine needs files in a folder of this machine"))?
            .to_path_buf();
        let folder = folder.as_path();
        files.make_folder("").map_err(|e| io("make the store's folder", e))?;
        let lock = files.lock_writer().map_err(second_writer)?;
        let env_path = folder.join(LMDB_FOLDER);
        let has_data = fs::exists(env_path.join("data.mdb")).map_err(|e| io("look for the LMDB file", e))?;
        check_format_stamp(files.as_ref(), ENGINE_FORMAT, &[], format_stamp, has_data, true)?;
        fs::create_dir_all(&env_path).map_err(|e| io("make the LMDB folder", e))?;
        // Before anything maps or replaces the file: the Store's own lock on this folder.
        let map_lock = WriterLock::take(&env_path).map_err(second_writer)?;
        clear_copy_folder(&env_path.join(COPY_FOLDER))?;
        // Owned from here: every refusal below closes it again.
        let env = OwnedEnv(open_env_with_readers(&env_path, max_readers)?);

        let mut txn = env.write_txn().map_err(|e| lmdb("begin a transaction", e))?;
        let records: Database<Bytes, Bytes> =
            env.create_database(&mut txn, Some("records")).map_err(|e| lmdb("open the records", e))?;
        let meta: Database<Bytes, Bytes> = env.create_database(&mut txn, Some("meta")).map_err(|e| lmdb("open the head", e))?;
        let sealed_head = meta.get(&txn, HEAD_KEY).map_err(|e| lmdb("read the head", e))?.map(<[u8]>::to_vec);
        let head = match sealed_head {
            Some(sealed) => {
                let plain = key
                    .open(0, &sealed)
                    .ok_or_else(|| Refusal::new(words::KEY_MISMATCH, "the key handed in does not open this store's files"))?;
                LogHead::read(&plain).ok_or_else(|| damaged("the head of the LMDB log cannot be read"))?
            }
            None => {
                let empty = records.len(&txn).map_err(|e| lmdb("count the records", e))? == 0
                    && meta.get(&txn, IMAGE_KEY).map_err(|e| lmdb("look for the image", e))?.is_none();
                if !empty {
                    return Err(damaged("the LMDB store has records and no head"));
                }
                let head = LogHead::first();
                meta.put(&mut txn, HEAD_KEY, &key.seal(0, &head.plain())).map_err(|e| lmdb("write the head", e))?;
                head
            }
        };
        let mut opening = Opening::new(None);
        let image_bytes = match head.image {
            None => 0,
            Some(hash) => {
                let generation = head.generation;
                let sealed = meta
                    .get(&txn, IMAGE_KEY)
                    .map_err(|e| lmdb("read the image", e))?
                    .ok_or_else(|| damaged(format!("the image {generation} that the log follows is missing")))?;
                if core_base::fingerprint::file_hash(sealed) != hash {
                    return Err(damaged(format!("the image {generation} is not the one the head names")));
                }
                let mut plain = Counted { from: key.open_stream(image_piece(generation), sealed.len(), sealed), bytes: 0 };
                opening.image(generation, &mut plain)?;
                plain.bytes
            }
        };
        let mut next_record = head.first_record;
        let mut log_bytes = 0u64;
        for (i, item) in records.iter(&txn).map_err(|e| lmdb("read the records", e))?.enumerate() {
            let (number_bytes, sealed) = item.map_err(|e| lmdb("read a record", e))?;
            let number = head.first_record + i as u64;
            if number_bytes != number.to_be_bytes() {
                return Err(damaged(format!("record {number} of the LMDB log is missing or out of place")));
            }
            let plain = key
                .open(number, sealed)
                .ok_or_else(|| damaged(format!("record {number} of the LMDB log does not open under its own number")))?;
            log_bytes += sealed.len() as u64;
            opening.record(number, &plain)?;
            next_record = number + 1;
        }
        txn.commit().map_err(|e| lmdb("finish the open", e))?;
        let blobs = BlobFiles::open(files.clone(), key.clone(), true)?;
        let engine = LmdbEngine {
            file: RwLock::new(Some(LmdbFile { env, records, meta })),
            folder: folder.to_path_buf(),
            key,
            head: RwLock::new(head),
            max_readers,
            log_bytes: AtomicU64::new(log_bytes),
            blobs,
            seam: Seam::new(Some(files)),
            _map_lock: map_lock,
            _lock: lock,
        };
        Ok((engine, opening.end(image_bytes, next_record)?))
    }
}

impl Engine for LmdbEngine {
    fn append(&self, number: u64, plain: &[u8]) -> Result<(), Refusal> {
        self.seam.alive()?;
        let sealed = self.key.seal(number, plain);
        self.seam.reached(CommitStep::Sealed)?;
        // Every early return below drops the transaction uncommitted: LMDB keeps the store as
        // it was, and (unlike the journal) nothing partial is left to cut away.
        // Shared read lock lets concurrent LMDB `RoTxn` readers execute beside this single writer.
        let file = read_lock(&self.file);
        let f = file.as_ref().ok_or_else(stopped)?;
        let mut txn = f.env.write_txn().map_err(|e| lmdb("begin a commit", e))?;
        f.records.put(&mut txn, &number.to_be_bytes()[..], &sealed).map_err(|e| lmdb("write a record", e))?;
        self.seam.reached(CommitStep::PartWritten)?;
        self.seam.reached(CommitStep::Written)?;
        if let Err(e) = txn.commit() {
            // A failed flush leaves the disk in doubt: stop until the store is opened again.
            self.seam.stop();
            return Err(lmdb("commit a record", e));
        }
        self.log_bytes.fetch_add(sealed.len() as u64, Ordering::SeqCst);
        self.seam.reached(CommitStep::Synced)
    }

    fn compact(&self, first_record: u64, image: &State) -> Result<u64, Refusal> {
        self.seam.alive()?;
        let old = *read_lock(&self.head);
        let generation = old.generation + 1;
        let len = image.image_len();
        let mut sealed = Vec::new();
        self.key
            .seal_stream(image_piece(generation), len, &mut sealed, |out| image.stream_image(Some(out)).map(|_| ()))
            .map_err(|e| io("seal the image", e))?;
        let head = LogHead { generation, first_record, image: Some(core_base::fingerprint::file_hash(&sealed)) };
        let sealed_head = self.key.seal(0, &head.plain());
        self.seam.reached(CompactionStep::ImageSealed)?;
        // One transaction for the whole switch; a step that stops drops it uncommitted.
        let file = read_lock(&self.file);
        let f = file.as_ref().ok_or_else(stopped)?;
        let mut txn = f.env.write_txn().map_err(|e| lmdb("begin a compaction", e))?;
        f.meta.put(&mut txn, IMAGE_KEY, &sealed).map_err(|e| lmdb("write the image", e))?;
        self.seam.reached(CompactionStep::ImagePartWritten)?;
        self.seam.reached(CompactionStep::ImageWritten)?;
        self.seam.reached(CompactionStep::ImageInPlace)?;
        f.records.clear(&mut txn).map_err(|e| lmdb("drop the records before the image", e))?;
        f.meta.put(&mut txn, HEAD_KEY, &sealed_head).map_err(|e| lmdb("write the head", e))?;
        self.seam.reached(CompactionStep::LogWritten)?;
        if let Err(e) = txn.commit() {
            self.seam.stop();
            return Err(lmdb("commit the compaction", e));
        }
        *write_lock(&self.head) = head;
        self.log_bytes.store(0, Ordering::SeqCst);
        self.seam.reached(CompactionStep::LogInPlace)?;
        // The old image was replaced inside the same transaction: nothing is left to remove.
        self.seam.reached(CompactionStep::OldImageRemoved)?;
        Ok(len as u64)
    }

    fn log_bytes(&self) -> u64 {
        self.log_bytes.load(Ordering::SeqCst)
    }

    /// Card T11, store-23: the environment's trees copied to a new file with no free page
    /// ([`copy_without_free_pages`]), which is opened in place of the old one. Until the rename
    /// the old file stands and the store goes on; from the rename on, a failure stops the store
    /// until it is opened again.
    fn copy_compact(&self) -> Result<bool, Refusal> {
        self.seam.alive()?;
        let env_path = self.folder.join(LMDB_FOLDER);
        let copy = env_path.join(COPY_FOLDER);
        let mut file = write_lock(&self.file);
        let f = file.as_ref().ok_or_else(stopped)?;
        clear_copy_folder(&copy)?;
        if let Err(refusal) = copy_without_free_pages(f, &copy) {
            let _ = fs::remove_dir_all(&copy);
            return Err(refusal);
        }
        let old = file.take().expect("checked above");
        let closing = old.env.0.clone().prepare_for_closing();
        drop(old);
        closing.wait();
        let switched = fs::rename(copy.join("data.mdb"), env_path.join("data.mdb"))
            .map_err(|e| io("put the copy of the LMDB file in place", e))
            .and_then(|()| fs::File::open(&env_path).and_then(|d| d.sync_all()).map_err(|e| io("flush the LMDB folder", e)))
            .and_then(|()| reopen(&env_path, self.max_readers));
        let _ = fs::remove_dir_all(&copy);
        match switched {
            Ok(reopened) => {
                *file = Some(reopened);
                Ok(true)
            }
            Err(refusal) => {
                self.seam.stop();
                Err(refusal)
            }
        }
    }

    fn stage_blob(&self, hash: &BlobHash, plain: &[u8]) -> Result<(), Refusal> {
        self.seam.alive()?;
        // As in the journal: a failed write of large bytes whose files could not be removed stops the store.
        self.blobs.stage(hash, plain).inspect_err(|e| if e.word != crate::files::STAGING_NOT_WRITTEN { self.seam.stop() })
    }

    fn begin_blob_upload(&self, upload_id: Id, now_ms: u64) -> Result<(), Refusal> {
        self.seam.alive()?;
        self.blobs.begin_upload(upload_id, now_ms)
    }

    fn append_blob_upload(&self, upload_id: Id, offset: u64, chunk: &[u8], now_ms: u64) -> Result<u64, Refusal> {
        self.seam.alive()?;
        self.blobs.append_upload(upload_id, offset, chunk, now_ms)
    }

    fn blob_upload_offset(&self, upload_id: Id) -> Option<u64> {
        self.blobs.upload_offset(upload_id)
    }

    fn finish_blob_upload(&self, upload_id: Id) -> Result<BlobUploadFinished, Refusal> {
        self.seam.alive()?;
        // As `stage_blob`: a file under its hash that may be there in part stops the store.
        self.blobs
            .finish_upload(upload_id, |_| Ok(false))
            .inspect_err(|e| if e.word != crate::files::STAGING_NOT_WRITTEN { self.seam.stop() })
    }

    fn cancel_blob_upload(&self, upload_id: Id) -> Result<bool, Refusal> {
        self.blobs.cancel_upload(upload_id)
    }

    fn sweep_blob_uploads(&self, now_ms: u64, ttl_ms: u64) -> Result<usize, Refusal> {
        self.blobs.sweep_expired_uploads(now_ms, ttl_ms)
    }

    fn cancel_all_blob_uploads(&self) {
        self.blobs.cancel_all_uploads();
    }

    fn has_blob(&self, hash: &BlobHash) -> bool {
        self.blobs.has(hash)
    }

    fn read_blob(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        self.blobs.read(hash)
    }

    fn blob_len(&self, hash: &BlobHash) -> Result<Option<u64>, Refusal> {
        self.blobs.len_plain(hash)
    }

    fn read_blob_range(
        &self,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<BlobRangeOutcome, Refusal> {
        self.blobs.read_range_checked(hash, range)
    }

    fn remove_blob(&self, hash: &BlobHash) -> Result<(), Refusal> {
        self.blobs.remove(hash)
    }

    fn sweep_blobs(&self, in_use: &dyn Fn(&BlobHash) -> Result<bool, Refusal>) -> Result<(), Refusal> {
        self.blobs.sweep(in_use)
    }

    fn seam(&self) -> &Seam {
        &self.seam
    }

    fn blob_files(&self) -> Result<Vec<BlobHash>, Refusal> {
        self.blobs.list()
    }

    fn facts(&self) -> EngineFacts {
        // The file's length less the pages LMDB's trees use and less its two meta pages: its free
        // pages, which keep the sealed records and images they held until they are reused. Counted
        // here once, so the list of carriers and the scrub decide on the same number.
        let file = read_lock(&self.file);
        let free = file.as_ref().and_then(|f| {
            let length = f.env.real_disk_size().ok()?;
            let used = f.env.non_free_pages_size().ok()?;
            let page = u64::from(f.records.stat(&f.env.read_txn().ok()?).ok()?.page_size);
            Some(length.saturating_sub(used).saturating_sub(2 * page))
        });
        let free = free.unwrap_or(0);
        EngineFacts {
            on_disk: true,
            image_generation: read_lock(&self.head).generation,
            pages: 0,
            superseded: false,
            free_page_bytes: Some(free),
        }
    }

    fn lmdb_max_readers(&self) -> Option<u32> {
        let file = read_lock(&self.file);
        file.as_ref().map(|f| f.env.info().maximum_number_of_readers)
    }

    fn lmdb_active_readers(&self) -> Option<u32> {
        let file = read_lock(&self.file);
        file.as_ref().map(|f| f.env.info().number_of_readers)
    }

    fn lmdb_read_record(&self, number: u64) -> Result<Option<Vec<u8>>, Refusal> {
        let file = read_lock(&self.file);
        let f = file.as_ref().ok_or_else(stopped)?;
        let txn = match f.env.read_txn() {
            Ok(txn) => txn,
            Err(heed::Error::Mdb(MdbError::ReadersFull)) => {
                // Reclaim any stale slots once before surfacing ReadersFull.
                let _ = f.env.clear_stale_readers();
                f.env
                    .read_txn()
                    .map_err(|e| lmdb("begin an LMDB read transaction", e))?
            }
            Err(e) => return Err(lmdb("begin an LMDB read transaction", e)),
        };
        let Some(sealed) = f
            .records
            .get(&txn, &number.to_be_bytes()[..])
            .map_err(|e| lmdb("read a record from LMDB", e))?
        else {
            return Ok(None);
        };
        let plain = self.key.open(number, sealed).ok_or_else(|| {
            damaged(format!(
                "record {number} of the LMDB log does not open under its own number"
            ))
        })?;
        Ok(Some(plain))
    }
}
