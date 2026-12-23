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

use crate::engine::{CommitStep, CompactionStep, Counted, Engine, EngineFacts, ImageWritten, LogHead, Opened, Opening, Seam, hold, image_piece};
use crate::files::{BlobFiles, LockTaken, StoreFiles, check_format_stamp, io, write_whole};
use crate::state::State;
use crate::{BlobHash, words};
use core_base::fingerprint::FileHasher;
use core_base::register::Refusal;
use core_rows::time::{Step, StepHandle, StepObserver};
use core_secret::FileKey;
use std::io::{ErrorKind, Read};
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
/// Version 7: a list of the word index holds the words of its row, and its postings and its word document are written
/// nowhere. A folder of version 6 opens: its postings, a row each, are packed as it opens, and it is version 7 from
/// then on ([`FORMATS_BEFORE`]). A build of version 6 refuses it: it would find no word of what is written from here.
pub(crate) const ENGINE_FORMAT: &str = "core-store journal 7";
/// The versions a build opens and goes on in its own.
const FORMATS_BEFORE: &[&str] = &["core-store journal 6"];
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
    /// Opens (or makes) the store in `files`. Gives the engine and the moment it holds: its image, then every record
    /// after it applied again. `steps`: the step profile's observer, when the host's is on.
    /// `beside_a_writer` is the relaxed constraint of the second open: when another store holds
    /// the lock, this one opens as a READER of the moment on disk and writes nothing (no removal
    /// of leftovers, no sweep; a reader stops at a torn tail without cutting it away).
    pub fn open(
        files: Arc<dyn StoreFiles>,
        key: Arc<FileKey>,
        format_stamp: &str,
        beside_a_writer: bool,
        steps: Option<&StepObserver>,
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
        check_format_stamp(files.as_ref(), ENGINE_FORMAT, FORMATS_BEFORE, format_stamp, has_journal, !reads_only)?;

        let read = Reading { files: files.as_ref(), key: &key, repair: !reads_only };
        let Moment { head, log_bytes, opened } = if reads_only { read.beside_the_writer(steps)? } else { read.moment(steps)? };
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
            log_bytes: AtomicU64::new(log_bytes),
            compress: AtomicBool::new(false),
            tail: Mutex::new(None),
            blobs,
            seam: Seam::new(Some(files_for_steps)),
            _lock: lock,
        };
        if reads_only {
            engine.seam.read_only();
        }
        Ok((engine, opened))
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

/// The plain records of a closed journal, in order: a test reads a record's stored form from the
/// bytes the engine wrote.
#[cfg(test)]
pub(crate) fn plain_records(files: &dyn StoreFiles, key: &FileKey) -> Result<Vec<Vec<u8>>, Refusal> {
    let read = Reading { files, key, repair: true };
    let journal = read.journal()?;
    let mut out = Vec::new();
    read.records(&journal, &mut |_, plain| {
        out.push(plain.to_vec());
        Ok(())
    })?;
    Ok(out)
}

/// What an open reads: the head, the bytes of the records the journal keeps, the moment.
struct Moment {
    head: LogHead,
    log_bytes: u64,
    opened: Opened,
}

/// The journal's bytes as kept, its head, and where the head ends.
struct Journal {
    bytes: Vec<u8>,
    head: LogHead,
    head_end: usize,
}

/// Where the records of a journal end, and the number the next one gets.
struct RecordsEnd {
    at: usize,
    next_record: u64,
}

/// One open's read of the files. `repair` (the writer): a torn tail is cut away and a lost first head is written again;
/// a reader stops at a torn tail (the writer's append under way) and sees a journal whose first head is not whole as
/// holding no record.
struct Reading<'a> {
    files: &'a dyn StoreFiles,
    key: &'a FileKey,
    repair: bool,
}

/// How often a reader beside the writer reads the journal and its image again when a compaction
/// switched the journal between the two reads.
const READS_BESIDE_A_COMPACTION: usize = 3;

impl Reading<'_> {
    /// The journal and the image it names.
    fn moment(&self, steps: Option<&StepObserver>) -> Result<Moment, Refusal> {
        let journal = self.journal()?;
        let mut opening = Opening::new(steps);
        let image_bytes = self.image(&journal.head, &mut opening)?;
        self.moment_after(&journal, opening, image_bytes)
    }

    fn moment_after(&self, journal: &Journal, mut opening: Opening<'_>, image_bytes: u64) -> Result<Moment, Refusal> {
        let end = self.records(journal, &mut |number, plain| opening.record(number, plain))?;
        let log_bytes = (end.at - journal.head_end) as u64;
        Ok(Moment { head: journal.head, log_bytes, opened: opening.end(image_bytes, end.next_record) })
    }

    /// The moment a reader beside the writer sees, with no write. The writer may compact between the
    /// read of the journal and the read of the image it names (the old image is then gone): when the
    /// journal's head names another generation by then, the reader reads both again instead of
    /// calling a sound store damaged.
    fn beside_the_writer(&self, steps: Option<&StepObserver>) -> Result<Moment, Refusal> {
        let mut reads = 1;
        loop {
            let journal = self.journal()?;
            let mut opening = Opening::new(steps);
            match self.image(&journal.head, &mut opening) {
                Ok(image_bytes) => return self.moment_after(&journal, opening, image_bytes),
                Err(refusal) => {
                    let switched = self.journal().is_ok_and(|now| now.head.generation != journal.head.generation);
                    if !switched || reads >= READS_BESIDE_A_COMPACTION {
                        return Err(refusal);
                    }
                    reads += 1;
                }
            }
        }
    }

    /// The journal's bytes and its head. A journal whose head never landed whole holds no record: the writer writes its
    /// head again. Only the first journal of a store can be in that state (a fresh journal takes the journal's name only
    /// once its head is flushed), so with an image beside it the head is damaged, not new.
    fn journal(&self) -> Result<Journal, Refusal> {
        let bytes = self.files.read(JOURNAL_FILE).map_err(|e| io("read the journal", e))?.unwrap_or_default();
        let (sealed, head_end) = match frame_at(&bytes, 0) {
            Frame::Whole { sealed, end } => (sealed, end),
            Frame::Torn => return self.first_head(),
            Frame::Damaged { end } if is_tail(&bytes, 0, end) => return self.first_head(),
            Frame::Damaged { .. } => return Err(damaged("the head of the journal is damaged and records follow it")),
        };
        let plain = self
            .key
            .open(0, sealed)
            .ok_or_else(|| Refusal::new(words::KEY_MISMATCH, "the key handed in does not open this store's files"))?;
        let head = LogHead::read(&plain).ok_or_else(|| damaged("the head of the journal cannot be read"))?;
        Ok(Journal { bytes, head, head_end })
    }

    fn first_head(&self) -> Result<Journal, Refusal> {
        if has_image(self.files)? {
            return Err(damaged("the head of the journal is lost and an image lies beside it"));
        }
        let head = LogHead::first();
        let bytes = if self.repair { frame_of(&self.key.seal(0, &head.plain())) } else { Vec::new() };
        if self.repair {
            write_whole(self.files, "", JOURNAL_FILE, &bytes)?;
        }
        Ok(Journal { head_end: bytes.len(), bytes, head })
    }

    /// Hands `take` the plain bytes of every record, in order, one at a time. A torn or damaged last record ends them,
    /// and the writer cuts it away; a damaged record with records after it refuses the open.
    fn records(
        &self,
        journal: &Journal,
        take: &mut dyn FnMut(u64, &[u8]) -> Result<(), Refusal>,
    ) -> Result<RecordsEnd, Refusal> {
        let bytes = &journal.bytes;
        let (mut at, mut number) = (journal.head_end, journal.head.first_record);
        while at < bytes.len() {
            match frame_at(bytes, at) {
                Frame::Whole { sealed, end } => {
                    let opened = self
                        .key
                        .open(number, sealed)
                        .ok_or_else(|| damaged(format!("record {number} of the journal does not open under its own number")))?;
                    let plain = compression::stored_form(opened).ok_or_else(|| {
                        damaged(format!(
                            "record {number} of the journal does not decompress to what it names"
                        ))
                    })?;
                    take(number, &plain)?;
                    (at, number) = (end, number + 1);
                    continue;
                }
                Frame::Damaged { end } if !is_tail(bytes, at, end) => {
                    return Err(damaged(format!("record {number} of the journal is damaged and records follow it")));
                }
                Frame::Torn | Frame::Damaged { .. } => {}
            }
            if self.repair {
                self.files.cut(JOURNAL_FILE, at as u64).map_err(|e| io("cut the journal back", e))?;
            }
            break;
        }
        Ok(RecordsEnd { at, next_record: number })
    }

    /// The image the head names, if it names one, handed to `opening` as it is read: one whole frame whose sealed bytes
    /// have the hash the head holds, opened under the generation's own number. Gives its bytes as kept. The seal holds
    /// each part before it is read; the hash is known at the end, so nothing is made of an image that is not the one.
    fn image(&self, head: &LogHead, opening: &mut Opening<'_>) -> Result<u64, Refusal> {
        let Some(hash) = head.image else {
            return Ok(0);
        };
        let generation = head.generation;
        let Some(mut file) = self.files.read_in_blocks(&image_file(generation)).map_err(|e| io("read the image", e))? else {
            return Err(damaged(format!("the image {generation} that the journal follows is missing")));
        };
        let not_the_one = || damaged(format!("the image {generation} is not the one the journal names"));
        let mut frame = [0; FRAME_HEAD];
        match file.read_exact(&mut frame) {
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Err(not_the_one()),
            read => read.map_err(|e| io("read the image", e))?,
        }
        let (length, rest) = frame.split_at(4);
        if rest[..4] != length_check(length) || rest[4..] != hash {
            return Err(not_the_one());
        }
        let length = u32::from_le_bytes([length[0], length[1], length[2], length[3]]) as usize;
        let mut sealed = Sealed { file, left: length, hash: FileHasher::new(), failed: None };
        let mut kept = Counted { from: self.key.open_stream(image_piece(generation), length, &mut sealed), bytes: 0 };
        let read = compression::stored_stream(&mut kept)
            .map_err(|e| damaged(format!("the image {generation} does not open under its own number ({e})")))
            .and_then(|mut plain| opening.image(generation, &mut plain));
        let kept_bytes = kept.bytes;
        drop(kept);
        if let Some(e) = sealed.failed.take() {
            return Err(io("read the image", e));
        }
        read?;
        let ends = sealed.file.read(&mut [0]).map_err(|e| io("read the image", e))? == 0;
        if !ends || sealed.left > 0 || sealed.hash.finish() != hash {
            return Err(not_the_one());
        }
        Ok(kept_bytes)
    }
}

/// The sealed bytes of an image as they are read from its file, hashed on the way.
struct Sealed {
    file: Box<dyn Read + Send>,
    left: usize,
    hash: FileHasher,
    /// Why the file gave no more, told apart from bytes that do not open.
    failed: Option<std::io::Error>,
}

impl Read for Sealed {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let most = out.len().min(self.left);
        match self.file.read(&mut out[..most]) {
            Ok(n) => {
                self.hash.update(&out[..n]);
                self.left -= n;
                Ok(n)
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => Err(e),
            Err(e) => {
                let told = std::io::Error::new(e.kind(), "the file of the image");
                self.failed = Some(e);
                Err(told)
            }
        }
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

    fn write_image(&self, image: &State) -> Result<ImageWritten, Refusal> {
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

    fn compact(&self, first_record: u64, image: &State) -> Result<u64, Refusal> {
        self.seam.alive()?;
        let _writing = hold(&self.writing);
        let old = *hold(&self.head);
        let generation = old.generation + 1;
        self.seam.reached(CompactionStep::ImageSealed)?;

        // Until the fresh journal takes the journal's name, an interrupted compaction leaves the
        // old journal and its image as they were, and the next open removes the rest.
        let name = image_file(generation);
        let tmp = format!("{name}.tmp");
        let (_, kept_bytes, hash) = self.wrote("write the image", self.stream_frame(image, generation, &tmp))?;
        let head = LogHead { generation, first_record, image: Some(hash) };
        let head_frame = frame_of(&self.key.seal(0, &head.plain()));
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
        Ok(kept_bytes)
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
