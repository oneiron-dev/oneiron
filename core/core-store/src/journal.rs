//! The engine on disk for the trial: one sealed image of the whole state, and an append-only
//! journal of the commits after it.
//!
//! The folder of one store holds, beside the files every engine on disk shares (`crate::files`:
//! the writer lock, the format stamp, `blobs/`):
//! - `oneiron.journal`: a head, then one frame per record. A frame is the length of the sealed
//!   bytes (u32 LE) with a 4-byte check of its own, their BLAKE3 hash (32 bytes), and the sealed
//!   bytes: the record sealed with the file key under its own number, so a record cannot be moved
//!   to another place. The head is piece 0, proves the key, and names the image the journal
//!   follows (its generation and the hash of its sealed bytes) and the number of its first
//!   record. Every append is flushed to the disk before the commit is published.
//! - `oneiron.image.<generation>`: after a compaction, one frame of the whole state sealed under
//!   the generation's own number. Generation 0 has no image.
//!
//! A record and an image may be compressed before they are sealed (the Setting `store.compression`):
//! the first byte under the seal says whether one is ([`compression`]), so one journal may hold both.
//! The head of a journal never is.
//!
//! At open the image the head names is read, then the journal after it. A torn or damaged LAST
//! record is dropped and the file is cut back to the record before it; a damaged record with
//! records after it refuses the open, so nothing that was committed before it is ever dropped
//! (ST-2). A compaction writes the new image and a fresh journal under temporary names, and the
//! rename of the fresh journal over the old one is the one step that switches: before it the old
//! journal names the old image, after it the new journal names the new one. Files no head names
//! are removed at open.

use crate::engine::{CommitStep, CompactionStep, Engine, EngineFacts, ImageWritten, LogHead, Opened, Seam, hold, image_piece};
use crate::files::{BlobFiles, LockTaken, StoreFiles, check_format_stamp, io, write_whole};
use crate::{BlobHash, words};
use core_base::register::Refusal;
use core_rows::time::{Step, StepHandle};
use core_secret::FileKey;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

mod compression;
#[cfg(test)]
mod compression_tests;
mod stream;
#[cfg(test)]
mod stream_tests;
use stream::Tail;

pub(crate) const JOURNAL_FILE: &str = "oneiron.journal";
const JOURNAL_TMP: &str = "oneiron.journal.tmp";
const IMAGE_PREFIX: &str = "oneiron.image.";

/// The format of this engine's files. It is part of the stamp: a store written by another
/// engine format is refused like one of another build (ST-4). Version 5: records and the image are
/// in the stored form (`core_rows::form`, version 1), and the feed of card T8 (a table of kinds
/// takes no commit number), so a folder of version 4 is refused, never read anew. Version 6: a
/// record may be a group of commits (plain reads that waited, then the record that had to be
/// durable), one frame and one sync; a folder of version 5 is refused with `store.format_mismatch`.
/// Compression did not raise it: every folder of version 6 opens as it did. A build from before
/// compression opens the folder too, and refuses the first compressed record or image as `store.damaged`.
pub(crate) const ENGINE_FORMAT: &str = "core-store journal 6";
/// The length (u32 LE), the first 4 bytes of the BLAKE3 hash of those 4 bytes, and the BLAKE3
/// hash of the sealed bytes. The length has its own check, so a damaged length is never read as
/// a frame cut short (which would drop every record after it).
const LENGTH_HEAD: usize = 4 + 4;
const FRAME_HEAD: usize = LENGTH_HEAD + 32;

pub(crate) fn image_file(generation: u64) -> String {
    format!("{IMAGE_PREFIX}{generation}")
}

fn length_check(length: &[u8]) -> [u8; 4] {
    let h = core_base::fingerprint::file_hash(length);
    [h[0], h[1], h[2], h[3]]
}

fn frame_of(sealed: &[u8]) -> Vec<u8> {
    let length = (sealed.len() as u32).to_le_bytes();
    let mut out = Vec::with_capacity(FRAME_HEAD + sealed.len());
    out.extend_from_slice(&length);
    out.extend_from_slice(&length_check(&length));
    out.extend_from_slice(&core_base::fingerprint::file_hash(sealed));
    out.extend_from_slice(sealed);
    out
}

enum Frame<'a> {
    Whole { sealed: &'a [u8], end: usize },
    /// The file ends inside the frame: an append that was cut short.
    Torn,
    /// The frame's bytes are not the ones its checks name. `end` is where it ends, when its
    /// length could be trusted.
    Damaged { end: Option<usize> },
}

fn frame_at(bytes: &[u8], at: usize) -> Frame<'_> {
    let rest = &bytes[at..];
    if rest.len() < LENGTH_HEAD {
        return Frame::Torn;
    }
    if length_check(&rest[..4]) != rest[4..LENGTH_HEAD] {
        return Frame::Damaged { end: None };
    }
    let len = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
    let end = at + FRAME_HEAD + len;
    if end > bytes.len() {
        return Frame::Torn;
    }
    let sealed = &rest[FRAME_HEAD..FRAME_HEAD + len];
    if core_base::fingerprint::file_hash(sealed)[..] != rest[LENGTH_HEAD..FRAME_HEAD] {
        return Frame::Damaged { end: Some(end) };
    }
    Frame::Whole { sealed, end }
}

/// A damaged frame with a checked length must end exactly at EOF. If the length check
/// failed, the append may have stopped inside the header, leaving only zeros after it.
fn is_tail(bytes: &[u8], at: usize, end: Option<usize>) -> bool {
    match end {
        Some(end) => end == bytes.len(),
        None => bytes[at + LENGTH_HEAD..].iter().all(|b| *b == 0),
    }
}

fn damaged(why: impl Into<String>) -> Refusal {
    Refusal::new(words::DAMAGED, why.into())
}

pub(crate) struct JournalEngine {
    files: Arc<dyn StoreFiles>,
    key: Arc<FileKey>,
    /// Held for each append and for a whole compaction: nothing is appended while the journal is replaced.
    writing: Mutex<()>,
    head: Mutex<LogHead>,
    log_bytes: AtomicU64,
    /// What is written from here on is compressed before it is sealed ([`Engine::keep_compressed`]).
    compress: AtomicBool,
    /// While an image is written beside the writer (q178): the frames appended since its moment, which the fresh
    /// journal carries after its head.
    tail: Mutex<Option<Tail>>,
    blobs: BlobFiles,
    seam: Seam,
    /// Dropped last, after the journal is closed (ST-1).
    _lock: Box<dyn Send + Sync>,
}

impl JournalEngine {
    /// Opens (or makes) the store in `files`. Gives the engine, the image and the plain bytes
    /// of every record after it, in order, for the door to apply again.
    /// `beside_a_writer` is the relaxed constraint of the second open: when another store holds
    /// the lock, this one opens as a READER of the moment on disk and writes nothing (no removal
    /// of leftovers, no sweep; a reader stops at a torn tail without cutting it away).
    pub fn open(
        files: Arc<dyn StoreFiles>,
        key: Arc<FileKey>,
        format_stamp: &str,
        beside_a_writer: bool,
    ) -> Result<(JournalEngine, Opened), Refusal> {
        crate::files::check_stamp_text(format_stamp)?;
        files.make_folder("").map_err(|e| io("make the store's folder", e))?;
        // The mode comes with the lock from the one call: only a strict acquisition writes.
        let (lock, reads_only) = match beside_a_writer {
            false => (files.lock_writer()?, false),
            true => match files.lock_writer_beside_another()? {
                LockTaken::Writer(lock) => (lock, false),
                LockTaken::ReaderBesideTheWriter(lock) => (lock, true),
            },
        };
        let has_journal = files.exists(JOURNAL_FILE).map_err(|e| io("look for the journal", e))?;
        if reads_only && !has_journal {
            return Err(Refusal::new(words::WRITER_LOCKED, "the writer has not made this store's journal yet; a reader opens a made store"));
        }
        check_format_stamp(files.as_ref(), ENGINE_FORMAT, format_stamp, has_journal)?;

        let (head, head_end, records, length, image, image_bytes) =
            if reads_only { read_beside_the_writer(files.as_ref(), &key)? } else { read_moment(files.as_ref(), &key, true)? };
        if !reads_only {
            remove_leftovers(files.as_ref(), head.generation)?;
        }
        let blobs = BlobFiles::open(files.clone(), key.clone(), !reads_only)?;
        let files_for_steps = files.clone();
        let engine = JournalEngine {
            files,
            key,
            writing: Mutex::new(()),
            head: Mutex::new(head),
            log_bytes: AtomicU64::new(length.saturating_sub(head_end as u64)),
            compress: AtomicBool::new(false),
            tail: Mutex::new(None),
            blobs,
            seam: Seam::new(Some(files_for_steps)),
            _lock: lock,
        };
        if reads_only {
            engine.seam.read_only();
        }
        Ok((engine, Opened { image, image_bytes, first_record: head.first_record, records }))
    }

    /// [`Engine::append`]; with the step profile's handle of the call the record is for, the ONE sync of the journal is
    /// read from its entry to its return (`journal_sync`), and the step after it (`publish`) begins at its return.
    fn append_with(
        &self,
        number: u64,
        plain: &[u8],
        steps: Option<&StepHandle>,
    ) -> Result<(), Refusal> {
        self.seam.alive()?;
        let kept = compression::to_seal(plain, self.keeps_compressed());
        let frame = frame_of(&self.key.seal(number, &kept));
        self.seam.reached(CommitStep::Sealed)?;
        let _writing = hold(&self.writing);
        self.seam.alive()?;
        // Part of the frame may be in the file after a failed append: the next open cuts it
        // away, and until then nothing more may be appended after it.
        self.wrote("append to the journal", self.files.append(JOURNAL_FILE, &frame))?;
        self.seam.reached(CommitStep::PartWritten)?;
        self.seam.reached(CommitStep::Written)?;
        Step::JournalSync.begins(steps);
        let synced = self.files.flush(JOURNAL_FILE);
        Step::Publish.begins(steps);
        self.wrote("flush the journal", synced)?;
        self.log_bytes.fetch_add(frame.len() as u64, Ordering::SeqCst);
        if let Some(Tail::Buffered(tail)) = hold(&self.tail).as_mut() {
            tail.extend_from_slice(&frame);
        }
        self.seam.reached(CommitStep::Synced)
    }

    /// One call of the boundary that writes: an `Err` stops the store until it is opened again
    /// (memory and disk may then disagree).
    fn wrote<T>(&self, what: &str, done: std::io::Result<T>) -> Result<T, Refusal> {
        done.map_err(|e| {
            self.seam.stop();
            io(what, e)
        })
    }
}

/// True when some image file (not a temporary one) is in the folder.
fn has_image(files: &dyn StoreFiles) -> Result<bool, Refusal> {
    let names = files.list("").map_err(|e| io("list the store's folder", e))?;
    Ok(names.iter().any(|n| n.starts_with(IMAGE_PREFIX) && !n.ends_with(".tmp")))
}

/// A journal whose head never landed whole holds no record: its head is written again. Only
/// the first journal of a store can be in that state (a fresh journal takes the journal's name
/// only once its head is flushed), so with an image beside it the head is damaged, not new.
fn write_first_head(files: &dyn StoreFiles, key: &FileKey) -> Result<(LogHead, usize, Vec<Vec<u8>>, u64), Refusal> {
    if has_image(files)? {
        return Err(damaged("the head of the journal is lost and an image lies beside it"));
    }
    let frame = frame_of(&key.seal(0, &LogHead::first().plain()));
    write_whole(files, "", JOURNAL_FILE, &frame)?;
    Ok((LogHead::first(), frame.len(), Vec::new(), frame.len() as u64))
}

/// The first head of a journal that never landed whole: the writer writes it again; a reader
/// sees no record, and refuses as the writer would when an image lies beside it.
fn first_head(files: &dyn StoreFiles, key: &FileKey, repair: bool) -> Result<(LogHead, usize, Vec<Vec<u8>>, u64), Refusal> {
    match repair {
        true => write_first_head(files, key),
        false if has_image(files)? => Err(damaged("the head of the journal is lost and an image lies beside it")),
        false => Ok((LogHead::first(), 0, Vec::new(), 0)),
    }
}

/// The plain records of a closed journal, in order: a test reads a record's stored form from the
/// bytes the engine wrote.
#[cfg(test)]
pub(crate) fn plain_records(files: &dyn StoreFiles, key: &FileKey) -> Result<Vec<Vec<u8>>, Refusal> {
    read_journal(files, key, true).map(|(_, _, records, _)| records)
}

/// What an open reads: the head, where it ends, the plain records, the length the journal keeps,
/// the plain image the head names, and the bytes of that image as kept (0: no image).
type Moment = (LogHead, usize, Vec<Vec<u8>>, u64, Option<Vec<u8>>, u64);

/// The journal and the image it names. `repair` (the writer): a torn tail is cut away and a lost
/// first head is written again.
fn read_moment(files: &dyn StoreFiles, key: &FileKey, repair: bool) -> Result<Moment, Refusal> {
    let (head, head_end, records, length) = read_journal(files, key, repair)?;
    let (image, image_bytes) = image_named(files, key, &head)?;
    Ok((head, head_end, records, length, image, image_bytes))
}

/// The plain image the head names, if it names one, and its bytes as kept.
fn image_named(
    files: &dyn StoreFiles,
    key: &FileKey,
    head: &LogHead,
) -> Result<(Option<Vec<u8>>, u64), Refusal> {
    let Some(hash) = &head.image else {
        return Ok((None, 0));
    };
    let generation = head.generation;
    let kept = read_image(files, key, generation, hash)?;
    let kept_bytes = kept.len() as u64;
    let plain = compression::stored_form(kept).ok_or_else(|| {
        damaged(format!(
            "the image {generation} does not decompress to what it names"
        ))
    })?;
    Ok((Some(plain), kept_bytes))
}

/// How often a reader beside the writer reads the journal and its image again when a compaction
/// switched the journal between the two reads.
const READS_BESIDE_A_COMPACTION: usize = 3;

/// The moment a reader beside the writer sees, with no write. The writer may compact between the
/// read of the journal and the read of the image it names (the old image is then gone): when the
/// journal's head names another generation by then, the reader reads both again instead of
/// calling a sound store damaged.
fn read_beside_the_writer(files: &dyn StoreFiles, key: &FileKey) -> Result<Moment, Refusal> {
    let mut reads = 1;
    loop {
        let (head, head_end, records, length) = read_journal(files, key, false)?;
        match image_named(files, key, &head) {
            Ok((image, image_bytes)) => {
                return Ok((head, head_end, records, length, image, image_bytes));
            }
            Err(refusal) => {
                let switched = read_journal(files, key, false).is_ok_and(|(now, ..)| now.generation != head.generation);
                if !switched || reads >= READS_BESIDE_A_COMPACTION {
                    return Err(refusal);
                }
                reads += 1;
            }
        }
    }
}

/// Reads the head and every record back. `repair` (the writer): writes the head of a new journal
/// and cuts a torn tail away; a reader stops at a torn tail (the writer's append under way) and
/// sees a journal whose first head is not whole as holding no record. Gives the head, where it
/// ends, the plain records and the length the journal keeps.
fn read_journal(files: &dyn StoreFiles, key: &FileKey, repair: bool) -> Result<(LogHead, usize, Vec<Vec<u8>>, u64), Refusal> {
    let bytes = files.read(JOURNAL_FILE).map_err(|e| io("read the journal", e))?.unwrap_or_default();
    let (head, head_end) = match frame_at(&bytes, 0) {
        Frame::Whole { sealed, end } => {
            let plain = key
                .open(0, sealed)
                .ok_or_else(|| Refusal::new(words::KEY_MISMATCH, "the key handed in does not open this store's files"))?;
            (LogHead::read(&plain).ok_or_else(|| damaged("the head of the journal cannot be read"))?, end)
        }
        Frame::Torn => return first_head(files, key, repair),
        Frame::Damaged { end } if is_tail(&bytes, 0, end) => return first_head(files, key, repair),
        Frame::Damaged { .. } => return Err(damaged("the head of the journal is damaged and records follow it")),
    };
    let mut records = Vec::new();
    let mut at = head_end;
    let cut_back = |at: usize| match repair {
        true => files.cut(JOURNAL_FILE, at as u64).map_err(|e| io("cut the journal back", e)),
        false => Ok(()),
    };
    while at < bytes.len() {
        let number = head.first_record + records.len() as u64;
        match frame_at(&bytes, at) {
            Frame::Whole { sealed, end } => {
                let opened = key
                    .open(number, sealed)
                    .ok_or_else(|| damaged(format!("record {number} of the journal does not open under its own number")))?;
                let plain = compression::stored_form(opened).ok_or_else(|| {
                    damaged(format!(
                        "record {number} of the journal does not decompress to what it names"
                    ))
                })?;
                records.push(plain);
                at = end;
            }
            Frame::Torn => {
                cut_back(at)?;
                return Ok((head, head_end, records, at as u64));
            }
            Frame::Damaged { end } => {
                if !is_tail(&bytes, at, end) {
                    return Err(damaged(format!("record {number} of the journal is damaged and records follow it")));
                }
                cut_back(at)?;
                return Ok((head, head_end, records, at as u64));
            }
        }
    }
    Ok((head, head_end, records, bytes.len() as u64))
}

/// Reads the image the head names: one whole frame whose sealed bytes have the hash the head
/// holds, opened under the generation's own number. Gives the image as kept.
fn read_image(files: &dyn StoreFiles, key: &FileKey, generation: u64, hash: &[u8; 32]) -> Result<Vec<u8>, Refusal> {
    let Some(bytes) = files.read(&image_file(generation)).map_err(|e| io("read the image", e))? else {
        return Err(damaged(format!("the image {generation} that the journal follows is missing")));
    };
    match frame_at(&bytes, 0) {
        Frame::Whole { sealed, end } if end == bytes.len() && core_base::fingerprint::file_hash(sealed) == *hash => key
            .open(image_piece(generation), sealed)
            .ok_or_else(|| damaged(format!("the image {generation} does not open under its own number"))),
        _ => Err(damaged(format!("the image {generation} is not the one the journal names"))),
    }
}

/// Removes what an interrupted compaction left: temporary files, and images no head names.
fn remove_leftovers(files: &dyn StoreFiles, generation: u64) -> Result<(), Refusal> {
    let named = image_file(generation);
    let mut removed = false;
    for name in files.list("").map_err(|e| io("list the store's folder", e))? {
        let leftover = name == JOURNAL_TMP || (name.starts_with(IMAGE_PREFIX) && name != named);
        if leftover {
            files.remove(&name).map_err(|e| io("remove what a compaction left", e))?;
            removed = true;
        }
    }
    if removed { files.flush_folder("").map_err(|e| io("flush the store's folder", e)) } else { Ok(()) }
}

impl Engine for JournalEngine {
    fn append(&self, number: u64, plain: &[u8]) -> Result<(), Refusal> {
        self.append_with(number, plain, None)
    }

    fn append_stepped(
        &self,
        number: u64,
        plain: &[u8],
        steps: Option<&StepHandle>,
    ) -> Result<(), Refusal> {
        self.append_with(number, plain, steps)
    }

    fn groups(&self) -> bool {
        true
    }

    fn keep_compressed(&self, on: bool) {
        self.compress.store(on, Ordering::SeqCst);
    }

    fn keeps_compressed(&self) -> bool {
        self.compress.load(Ordering::SeqCst)
    }

    fn splits_image(&self) -> bool {
        true
    }

    fn begin_image(&self) -> Result<(), Refusal> {
        self.seam.alive()?;
        let _writing = hold(&self.writing);
        let reader = self.files.follow(JOURNAL_FILE).map_err(|e| io("follow the journal", e))?;
        *hold(&self.tail) = Some(Tail::new(reader, self.log_bytes()));
        Ok(())
    }

    fn write_image(&self, image: &crate::state::State) -> Result<ImageWritten, Refusal> {
        self.seam.alive()?;
        let old_generation = hold(&self.head).generation;
        let generation = old_generation + 1;
        let name = image_file(generation);
        let tmp = format!("{name}.tmp");
        let frame = self.stream_frame(image, generation, &tmp);
        let (plain_bytes, kept_bytes, hash) = self.wrote("write the image", frame)?;
        self.seam.alive()?;
        self.wrote("put the image in place", self.files.rename(&tmp, &name))?;
        self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        Ok(ImageWritten { plain_bytes, kept_bytes, generation, hash, old_generation })
    }

    fn cut_log(&self, written: ImageWritten, first_record: u64) -> Result<(), Refusal> {
        let head = LogHead { generation: written.generation, first_record, image: Some(written.hash) };
        let frame = frame_of(&self.key.seal(0, &head.plain()));
        self.replace_log(head, frame)?;
        if written.old_generation > 0 {
            self.wrote("remove the old image", self.files.remove(&image_file(written.old_generation)))?;
            self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        }
        Ok(())
    }

    fn drop_image(&self) {
        *hold(&self.tail) = None;
    }

    fn compact(&self, first_record: u64, image: &[u8]) -> Result<u64, Refusal> {
        self.seam.alive()?;
        let _writing = hold(&self.writing);
        let old = *hold(&self.head);
        let generation = old.generation + 1;
        let kept = compression::to_seal(image, self.keeps_compressed());
        let sealed = self.key.seal(image_piece(generation), &kept);
        let image_frame = frame_of(&sealed);
        let head = LogHead { generation, first_record, image: Some(core_base::fingerprint::file_hash(&sealed)) };
        let head_frame = frame_of(&self.key.seal(0, &head.plain()));
        self.seam.reached(CompactionStep::ImageSealed)?;

        // Until the fresh journal takes the journal's name, an interrupted compaction leaves the
        // old journal and its image as they were, and the next open removes the rest.
        let name = image_file(generation);
        let tmp = format!("{name}.tmp");
        self.wrote("write the image", self.files.write_new(&tmp, &image_frame))?;
        self.seam.reached(CompactionStep::ImagePartWritten)?;
        self.seam.reached(CompactionStep::ImageWritten)?;
        self.wrote("put the image in place", self.files.rename(&tmp, &name))?;
        self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        self.seam.reached(CompactionStep::ImageInPlace)?;

        self.wrote("write the fresh journal", self.files.write_new(JOURNAL_TMP, &head_frame))?;
        self.seam.reached(CompactionStep::LogWritten)?;
        self.wrote("put the fresh journal in place", self.files.rename(JOURNAL_TMP, JOURNAL_FILE))?;
        *hold(&self.head) = head;
        self.log_bytes.store(0, Ordering::SeqCst);
        // The switch may not be on the disk until the folder is flushed: a commit appended
        // before that could be lost with it, so a failure here stops the store.
        self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        self.seam.reached(CompactionStep::LogInPlace)?;
        if old.generation > 0 {
            // A removal that fails stops the store like any failed step (the old image may still
            // hold a row the moment no longer has); the next open removes an image no head names.
            self.wrote("remove the old image", self.files.remove(&image_file(old.generation)))?;
            self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        }
        self.seam.reached(CompactionStep::OldImageRemoved)?;
        Ok(kept.len() as u64)
    }

    fn log_bytes(&self) -> u64 {
        self.log_bytes.load(Ordering::SeqCst)
    }

    fn stage_blob(&self, hash: &BlobHash, plain: &[u8]) -> Result<(), Refusal> {
        self.seam.alive()?;
        // A write of large bytes that failed and whose files could not be removed may be on the disk in part, or
        // there and not durable: the store stops, and the next open sweeps what no row uses.
        self.blobs.stage(hash, plain).inspect_err(|e| if e.word != crate::files::STAGING_NOT_WRITTEN { self.seam.stop() })
    }

    fn has_blob(&self, hash: &BlobHash) -> bool {
        self.blobs.has(hash)
    }

    fn read_blob(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        self.blobs.read(hash)
    }

    fn remove_blob(&self, hash: &BlobHash) -> Result<(), Refusal> {
        self.blobs.remove(hash)
    }

    fn sweep_blobs(&self, in_use: &dyn Fn(&BlobHash) -> bool) -> Result<(), Refusal> {
        self.blobs.sweep(in_use)
    }

    fn seam(&self) -> &Seam {
        &self.seam
    }

    fn blob_files(&self) -> Result<Vec<BlobHash>, Refusal> {
        self.blobs.list()
    }

    fn facts(&self) -> EngineFacts {
        EngineFacts { on_disk: true, image_generation: hold(&self.head).generation, free_page_bytes: None }
    }
}
