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

use crate::engine::{CommitStep, Engine, EngineFacts, LogHead, Opened, Opening, Room, Seam, hold};
use crate::files::{BlobFiles, LockTaken, StoreFiles, check_format_stamp, io, write_whole};
use crate::pages::cache::{Cache, Counted as PagesCounted, DEFAULT_CACHE_BYTES, Memory};
use crate::pages::carry_over;
use crate::pages::file::FileName;
use crate::pages::packing::{LargeKept, LargeListCopy, LargeListEntry, LargeMoved, TextsMoved};
use crate::pages::stand::{Open, Stand};
use crate::state::State;
use crate::{BlobHash, BlobRangeOutcome, BlobUploadFinished, ByteRange, words};
use core_base::Id;
use core_base::register::Refusal;
use core_rows::time::{Step, StepHandle, StepObserver};
use core_secret::{FileKey, SealPurpose};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub(crate) mod compression;
#[cfg(test)]
mod compression_tests;
#[cfg(test)]
mod large_tests;
pub(crate) mod paged;
mod stream;
#[cfg(test)]
mod stream_tests;
#[cfg(test)]
pub(crate) use crate::pages::carry_over::image_file;
use paged::{Erase, Erased, Flush, Flushed, Head, MoveLarge};
use stream::Tail;

pub(crate) const JOURNAL_FILE: &str = "oneiron.journal";
const NOT_THE_KEY: &str = "the key handed in does not open this store's files";
const JOURNAL_TMP: &str = "oneiron.journal.tmp";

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
/// Version 8: a moment stands on a list of files of pages (`crate::pages`), and the head of the journal names the
/// list where it named one image. A folder of version 6 or 7 opens by the reader of its one image
/// (`crate::pages::carry_over`) and is carried over by its first compaction; it is version 8 from its first open
/// on. A build of version 7 refuses it (`store.format_mismatch`): it would read a list as no head at all.
/// Version 9: the list in the head of the journal names, for every copy of a file, its packing, its place and when it
/// was last read good, and it names the large files kept in pieces (`crate::pages::packing`), each copy a file of
/// pages of its own. A folder of version 8 opens as it lies, with no conversion by hand (its head is read by what
/// the head itself says, [`paged::ListHead::read`]; its large bytes lie sealed whole until a move), and is version 9
/// from its first open on. A build of version 8 refuses it (`store.format_mismatch`): it would not read the head,
/// and would remove the files of the large bytes as files no head names.
/// Version 10: the body of a row may leave its page for a file of bodies packed as the pair of its tier says
/// (`crate::pages::PART_BODY`); the row's entry stays in its page and names the body's hash and length, and the
/// list of the files of rows names the files of bodies after them, each with its packing. A folder of version 9
/// opens as it lies (no body of it has left its page) and is version 10 from its first open on. A build of
/// version 9 refuses it (`store.format_mismatch`): it would read a row whose body left as a page that cannot be
/// read, and a file of bodies as a file of rows.
/// Version 11: a file of bodies may have SEVERAL COPIES, each a file of its own under its own name that the one
/// entry of the list names (piece A3 of `a-program-names-the-tier-of-a-thing`), and a packing may say ONE UNIT.
/// The head is laid out as in version 10 (it held the copies of every file from version 9 on). A folder of
/// version 10 opens as it lies (each file of bodies of it has one copy) and is version 11 from its first open on.
/// A build of version 10 refuses it (`store.format_mismatch`): it would know one file of each entry of the list
/// and remove a second copy as a file no head names.
pub(crate) const ENGINE_FORMAT: &str = "core-store journal 11";
/// The versions a build opens and goes on in its own.
const FORMATS_BEFORE: &[&str] = &[
    "core-store journal 6",
    "core-store journal 7",
    "core-store journal 8",
    "core-store journal 9",
    "core-store journal 10",
];
/// The length (u32 LE), the first 4 bytes of the BLAKE3 hash of those 4 bytes, and the BLAKE3
/// hash of the sealed bytes. The length has its own check, so a damaged length is never read as
/// a frame cut short (which would drop every record after it).
const LENGTH_HEAD: usize = 4 + 4;
pub(crate) const FRAME_HEAD: usize = LENGTH_HEAD + 32;

pub(crate) fn length_check(length: &[u8]) -> [u8; 4] {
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

pub(crate) enum Frame<'a> {
    Whole { sealed: &'a [u8], end: usize },
    /// The file ends inside the frame: an append that was cut short.
    Torn,
    /// The frame's bytes are not the ones its checks name. `end` is where it ends, when its
    /// length could be trusted.
    Damaged { end: Option<usize> },
}

pub(crate) fn frame_at(bytes: &[u8], at: usize) -> Frame<'_> {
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

pub(crate) fn damaged(why: impl Into<String>) -> Refusal {
    Refusal::new(words::DAMAGED, why.into())
}

pub(crate) struct JournalEngine {
    files: Arc<dyn StoreFiles>,
    key: Arc<FileKey>,
    /// Held for each append and for a whole compaction: nothing is appended while the journal is replaced.
    writing: Mutex<()>,
    head: Mutex<Head>,
    /// Doomed files of pages replaced by an ordinary compaction while a snapshot still stands on
    /// them: named by `old_carriers` and removed at once by an erase or scrub.
    doomed: Mutex<Vec<paged::Doomed>>,
    /// What is held of the files of pages in memory, under the one number.
    cache: Arc<Cache>,
    /// The most bytes the journal and the files of pages may take at their place ([`paged::FREE`]: the disk's end).
    room: AtomicU64,
    log_bytes: AtomicU64,
    /// What is written from here on is compressed before it is sealed ([`Engine::keep_compressed`]).
    compress: AtomicBool,
    /// While an image is written beside the writer (q178): the frames appended since its moment, which the fresh
    /// journal carries after its head.
    tail: Mutex<Option<Tail>>,
    blobs: BlobFiles,
    /// The plain bytes of the large files that have a copy in memory, each once it was read or moved.
    /// The list of large files itself lives in `head` alone (one list, updated only after a durable switch).
    held_large: std::sync::RwLock<HashMap<[u8; 32], Arc<Vec<u8>>>>,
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
        check_format_stamp(
            files.as_ref(),
            ENGINE_FORMAT,
            FORMATS_BEFORE,
            format_stamp,
            has_journal,
            false,
        )?;

        let cache = Arc::new(Cache::new(Memory::Most(DEFAULT_CACHE_BYTES)));
        let read = Reading { files: &files, key: &key, cache: &cache, repair: !reads_only };
        let read = if reads_only { read.beside_the_writer(steps) } else { read.moment(steps) };
        let Moment { head, log_bytes, opened } = read?;
        if !reads_only {
            check_format_stamp(
                files.as_ref(),
                ENGINE_FORMAT,
                FORMATS_BEFORE,
                format_stamp,
                has_journal,
                true,
            )?;
            remove_leftovers(files.as_ref(), &head)?;
        }
        let blobs = BlobFiles::open(files.clone(), key.clone(), !reads_only)?;
        let files_for_steps = files.clone();
        let engine = JournalEngine {
            files,
            key,
            writing: Mutex::new(()),
            head: Mutex::new(head),
            doomed: Mutex::new(Vec::new()),
            cache,
            room: AtomicU64::new(paged::FREE),
            log_bytes: AtomicU64::new(log_bytes),
            compress: AtomicBool::new(false),
            tail: Mutex::new(None),
            blobs,
            held_large: std::sync::RwLock::new(HashMap::new()),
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
        room: Room,
    ) -> Result<(), Refusal> {
        self.seam.alive()?;
        let kept = compression::to_seal(plain, self.keeps_compressed());
        let frame = frame_of(&self.key.seal(number, &kept));
        if room == Room::Ordinary {
            self.room_for_a_record(frame.len() as u64)?;
        }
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

/// The plain records of a closed journal, in order: a test reads a record's stored form from the
/// bytes the engine wrote.
#[cfg(test)]
pub(crate) fn plain_records(files: &dyn StoreFiles, key: &FileKey) -> Result<Vec<Vec<u8>>, Refusal> {
    let journal = read_journal(files, key, true)?;
    let read = Records { files, key, repair: true };
    let mut out = Vec::new();
    read.records(&journal, &mut |_, plain| {
        out.push(plain.to_vec());
        Ok(())
    })?;
    Ok(out)
}

/// What an open reads: the head, the bytes of the records the journal keeps, the moment.
struct Moment {
    head: Head,
    log_bytes: u64,
    opened: Opened,
}

/// The journal's bytes as kept, its head, and where the head ends.
struct Journal {
    bytes: Vec<u8>,
    head: Head,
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
    files: &'a Arc<dyn StoreFiles>,
    key: &'a Arc<FileKey>,
    cache: &'a Arc<Cache>,
    repair: bool,
}

/// The read of a journal's records.
struct Records<'a> {
    files: &'a dyn StoreFiles,
    key: &'a FileKey,
    repair: bool,
}

/// How often a reader beside the writer reads the journal and what it names again when a compaction
/// switched the journal between the two reads.
const READS_BESIDE_A_COMPACTION: usize = 3;

impl Reading<'_> {
    fn journal(&self) -> Result<Journal, Refusal> {
        read_journal(self.files.as_ref(), self.key, self.repair)
    }

    /// The journal and what its head names: a list of files of pages, or the one image of a folder of before.
    fn moment(&self, steps: Option<&StepObserver>) -> Result<Moment, Refusal> {
        let journal = self.journal()?;
        self.moment_of(&journal, steps)
    }

    fn moment_of(&self, journal: &Journal, steps: Option<&StepObserver>) -> Result<Moment, Refusal> {
        let mut opening = Opening::new(steps);
        let stand = Stand::empty(self.files.clone(), self.key.clone(), self.cache.clone());
        let image_bytes = match &journal.head {
            Head::Image(head) => {
                let bytes = carry_over::image(self.files.as_ref(), self.key, head, &mut opening)?;
                opening.on_files(stand, head.generation > 0);
                bytes
            }
            Head::List(head) => self.list(head, stand, &mut opening)?,
        };
        let records = Records { files: self.files.as_ref(), key: self.key, repair: self.repair };
        let end = records.records(journal, &mut |number, plain| opening.record(number, plain))?;
        let log_bytes = (end.at - journal.head_end) as u64;
        let opened = opening.end(image_bytes, end.next_record)?;
        Ok(Moment { head: journal.head.clone(), log_bytes, opened })
    }

    /// The files the head names, each opened (its head and its first keys read, and no page of rows). Of the file of
    /// the words the sums and the columns are read. Gives the bytes of the file of the words.
    fn list(&self, head: &paged::ListHead, mut stand: Stand, opening: &mut Opening<'_>) -> Result<u64, Refusal> {
        let open = |listed: &crate::pages::Listed| {
            Open::open(self.files, self.key, self.cache, listed.clone()).map_err(|unread| unread.to_a_writer())
        };
        // The list of the files of rows names the files of bodies too: each of those says its packing.
        let of_bodies = |listed: &&crate::pages::Listed| listed.packing_of_bodies().is_some();
        let (bodies, rows): (Vec<_>, Vec<_>) = head.rows.files().iter().partition(of_bodies);
        stand.rows = rows.into_iter().map(open).collect::<Result<_, _>>()?;
        stand.bodies = bodies.into_iter().map(open).collect::<Result<_, _>>()?;
        stand.made = head.made.files().iter().map(open).collect::<Result<_, _>>()?;
        stand.words = head.words.as_ref().map(open).transpose()?;
        opening.list(head, stand)?;
        Ok(head.words.as_ref().map_or(0, |words| words.bytes))
    }

    /// The moment a reader beside the writer sees, with no write. The writer may compact between the
    /// read of the journal and the read of what it names (a file may then be gone, or the list be another):
    /// when the journal's head is another by then, the reader reads both again instead of calling a
    /// sound store damaged, or standing on a list the writer has left.
    fn beside_the_writer(&self, steps: Option<&StepObserver>) -> Result<Moment, Refusal> {
        let mut reads = 1;
        loop {
            let journal = self.journal()?;
            let read = self.moment_of(&journal, steps);
            let switched = self
                .journal()
                .is_ok_and(|now| now.head.generation() != journal.head.generation());
            if !switched || reads >= READS_BESIDE_A_COMPACTION {
                return read;
            }
            reads += 1;
        }
    }
}

/// The journal's bytes and its head. A journal whose head never landed whole holds no record: the writer writes its
/// head again. Only the first journal of a store can be in that state (a fresh journal takes the journal's name only
/// once its head is flushed), so with an image or a file of pages beside it the head is damaged, not new.
fn read_journal(files: &dyn StoreFiles, key: &FileKey, repair: bool) -> Result<Journal, Refusal> {
    let bytes = files
        .read(JOURNAL_FILE)
        .map_err(|e| io("read the journal", e))?
        .unwrap_or_default();
    let (sealed, head_end) = match frame_at(&bytes, 0) {
        Frame::Whole { sealed, end } => (sealed, end),
        Frame::Torn => return first_head(files, key, repair),
        Frame::Damaged { end } if is_tail(&bytes, 0, end) => return first_head(files, key, repair),
        Frame::Damaged { .. } => return Err(damaged("the head of the journal is damaged and records follow it")),
    };
    let plain = key
        .open(0, sealed)
        .ok_or_else(|| Refusal::new(words::KEY_MISMATCH, NOT_THE_KEY))?;
    let head = Head::read(&plain).ok_or_else(|| damaged("the head of the journal cannot be read"))?;
    Ok(Journal { bytes, head, head_end })
}

fn first_head(files: &dyn StoreFiles, key: &FileKey, repair: bool) -> Result<Journal, Refusal> {
    if carry_over::has_image(files)? {
        return Err(damaged("the head of the journal is lost and an image lies beside it"));
    }
    let names = files.list("").map_err(|e| io("list the store's folder", e))?;
    if names.iter().any(|name| FileName::of_file(name).is_some()) {
        return Err(damaged("the head of the journal is lost and a file of pages lies beside it"));
    }
    let head = LogHead::first();
    let bytes = if repair { frame_of(&key.seal(0, &head.plain())) } else { Vec::new() };
    if repair {
        write_whole(files, "", JOURNAL_FILE, &bytes)?;
    }
    Ok(Journal { head_end: bytes.len(), bytes, head: Head::Image(head) })
}

impl Records<'_> {
    /// Hands `take` the plain bytes of every record, in order, one at a time. A torn or damaged last record ends them,
    /// and the writer cuts it away; a damaged record with records after it refuses the open.
    fn records(
        &self,
        journal: &Journal,
        take: &mut dyn FnMut(u64, &[u8]) -> Result<(), Refusal>,
    ) -> Result<RecordsEnd, Refusal> {
        let bytes = &journal.bytes;
        let (mut at, mut number) = (journal.head_end, journal.head.first_record());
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

}

/// Removes what an interrupted compaction left: temporary files, images no head names, and files of pages no
/// head names.
fn remove_leftovers(files: &dyn StoreFiles, head: &Head) -> Result<(), Refusal> {
    let mut removed = false;
    for name in files.list("").map_err(|e| io("list the store's folder", e))? {
        if paged::is_leftover(head, &name) {
            files.remove(&name).map_err(|e| io("remove what a compaction left", e))?;
            removed = true;
        }
    }
    if removed { files.flush_folder("").map_err(|e| io("flush the store's folder", e)) } else { Ok(()) }
}

impl Engine for JournalEngine {
    fn append(&self, number: u64, plain: &[u8]) -> Result<(), Refusal> {
        self.append_with(number, plain, None, Room::Ordinary)
    }

    fn append_stepped(
        &self,
        number: u64,
        plain: &[u8],
        steps: Option<&StepHandle>,
    ) -> Result<(), Refusal> {
        self.append_with(number, plain, steps, Room::Ordinary)
    }

    fn append_with_room(
        &self,
        number: u64,
        plain: &[u8],
        steps: Option<&StepHandle>,
        room: Room,
    ) -> Result<(), Refusal> {
        self.append_with(number, plain, steps, room)
    }

    fn check_room(&self, asked: u64) -> Result<(), Refusal> {
        self.room_for_a_record(asked)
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

    fn begin_image(&self) -> Result<(), Refusal> {
        self.seam.alive()?;
        let _writing = hold(&self.writing);
        let reader = self.files.follow(JOURNAL_FILE).map_err(|e| io("follow the journal", e))?;
        *hold(&self.tail) = Some(Tail::new(reader, self.log_bytes()));
        Ok(())
    }

    fn keeps_pages(&self) -> bool {
        true
    }

    fn flush(&self, job: Flush<'_>) -> Result<Flushed, Refusal> {
        self.flush_pages(job)
    }

    fn erase(&self, job: Erase<'_>) -> Result<Erased, Refusal> {
        self.erase_pages(job)
    }

    /// A name for a file of pages when the caller of a compaction handed none in: the first bytes of the hash
    /// of a seal Secret makes now. Every seal draws fresh randomness there; the Store draws none.
    fn fresh_name(&self) -> Option<FileName> {
        let bound: &[u8] = b"core-store a name for a file of pages";
        let sealed = self.key.seal_for(SealPurpose::Image, bound, &[]);
        let mut name = [0; 16];
        name.copy_from_slice(&core_base::fingerprint::file_hash(&sealed)[..16]);
        Some(FileName(name))
    }

    fn hold_under(&self, memory: Memory) {
        JournalEngine::hold_under(self, memory);
    }

    fn keep_within(&self, room: Option<u64>) {
        self.room.store(room.unwrap_or(paged::FREE), Ordering::SeqCst);
    }

    fn pages_counted(&self) -> Option<PagesCounted> {
        Some(self.cache.counted())
    }

    fn drop_image(&self) {
        *hold(&self.tail) = None;
    }

    /// The journal compacts through its files of pages ([`Engine::flush`]); it keeps no image of the whole state.
    fn compact(&self, _first_record: u64, _image: &State) -> Result<u64, Refusal> {
        Err(Refusal::new(words::STOPPED, "the journal keeps no image of the whole state".to_string()))
    }

    #[cfg(test)]
    fn image_of_before(&self, first_record: u64, image: &State) -> Result<u64, Refusal> {
        self.compact_to_an_image(first_record, image)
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
            .finish_upload(upload_id, |hash| self.has_large_copy_in_folder_checked(hash))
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
        self.blobs.has(hash) || self.has_large_copy_in_folder(hash)
    }

    fn lists_large(&self, hash: &BlobHash) -> bool {
        JournalEngine::lists_large(self, hash)
    }

    fn read_blob(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        self.read_large(hash)
    }

    fn blob_len(&self, hash: &BlobHash) -> Result<Option<u64>, Refusal> {
        match self.blobs.len_plain(hash)? {
            Some(len) => Ok(Some(len)),
            None => Ok(self.read_large(hash)?.map(|bytes| bytes.len() as u64)),
        }
    }

    fn read_blob_range(
        &self,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<BlobRangeOutcome, Refusal> {
        match self.blobs.read_range_checked(hash, range)? {
            BlobRangeOutcome::Missing => {
                Ok(BlobRangeOutcome::from_plain(self.read_large(hash)?, range))
            }
            outcome => Ok(outcome),
        }
    }

    /// Every copy goes: the file as it was staged, and each copy the list names (head switched
    /// durably on disk before any listed copy is removed).
    fn remove_blob(&self, hash: &BlobHash) -> Result<(), Refusal> {
        self.remove_blobs(std::slice::from_ref(hash))
    }

    fn remove_blobs(&self, hashes: &[BlobHash]) -> Result<(), Refusal> {
        if hashes.is_empty() {
            return Ok(());
        }
        let mut first_err = None;
        for hash in hashes {
            if let Err(e) = self.blobs.remove(hash)
                && first_err.is_none()
            {
                first_err = Some(e);
            }
        }
        if let Err(e) = self
            .files
            .flush_folder(crate::files::BLOB_FOLDER)
            .map_err(|e| io("flush the folder of large bytes", e))
            && first_err.is_none()
        {
            first_err = Some(e);
        }
        if let Err(e) = self.remove_large_many(hashes)
            && first_err.is_none()
        {
            first_err = Some(e);
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn large_list_in_memory(&self) -> Option<Vec<LargeListEntry>> {
        Some(self.large_list_now())
    }

    fn large_list_on_disk(&self) -> Result<Option<Vec<LargeListEntry>>, Refusal> {
        self.read_large_list_on_disk().map(Some)
    }

    fn move_texts(&self, job: paged::MoveTexts<'_>) -> Result<(Arc<Stand>, TextsMoved), Refusal> {
        self.move_texts_now(job)
    }

    fn reads_at(&self, at: u64) {
        self.cache.reads_at(at);
    }

    fn good_reads_wait(&self) -> bool {
        self.good_reads_wait_now()
    }

    fn keep_good_reads(&self) -> Result<bool, Refusal> {
        self.keep_good_reads_now()
    }

    fn text_list_in_memory(&self) -> Option<Vec<LargeListCopy>> {
        Some(self.body_list_now())
    }

    fn text_list_on_disk(&self) -> Result<Option<Vec<LargeListCopy>>, Refusal> {
        self.read_body_list_on_disk().map(Some)
    }

    /// The file as it was staged goes too where a copy the list names is there and reads good: a move cut after its
    /// switch left it. That the list names the bytes is no copy of them ([`JournalEngine::sweep_large`]).
    fn sweep_blobs(&self, in_use: &dyn Fn(&BlobHash) -> Result<bool, Refusal>) -> Result<(), Refusal> {
        let spare = self.sweep_large(in_use)?;
        self.blobs.sweep(&|hash| Ok(in_use(hash)? && !spare.contains(hash)))
    }

    fn large_kept(&self, hash: &BlobHash) -> Option<LargeKept> {
        self.large_kept_now(hash)
    }

    fn lists_files(&self) -> bool {
        matches!(&*hold(&self.head), Head::List(_))
    }

    fn move_large(&self, job: MoveLarge<'_>) -> Result<LargeMoved, Refusal> {
        self.move_large_now(job)
    }

    fn seam(&self) -> &Seam {
        &self.seam
    }

    fn blob_files(&self) -> Result<Vec<BlobHash>, Refusal> {
        let mut kept = self.blobs.list()?;
        kept.extend(self.large_listed());
        kept.sort();
        kept.dedup();
        Ok(kept)
    }

    fn facts(&self) -> EngineFacts {
        let doomed = self.live_doomed_count();
        let head = hold(&self.head);
        let (pages, superseded) = match &*head {
            Head::List(list) => (
                (list.rows.files().len() + list.made.files().len()) as u64 + doomed,
                list.superseded || doomed > 0,
            ),
            Head::Image(_) => (doomed, doomed > 0),
        };
        let image_generation = match &*head {
            Head::Image(image) => image.generation,
            Head::List(_) => 0,
        };
        EngineFacts { on_disk: true, image_generation, pages, superseded, free_page_bytes: None }
    }
}

/// A folder as a build of before format 8 left it, for the proofs of its carrying over: one image of the whole
/// state under the next generation's name, and a fresh journal whose head names it.
#[cfg(test)]
impl JournalEngine {
    pub(crate) fn compact_to_an_image(&self, first_record: u64, image: &State) -> Result<u64, Refusal> {
        self.seam.alive()?;
        let _writing = hold(&self.writing);
        let generation = hold(&self.head).generation() + 1;
        let name = image_file(generation);
        let tmp = format!("{name}.tmp");
        let frame = self.stream_frame(image, generation, &tmp);
        let (_, kept_bytes, hash) = self.wrote("write the image", frame)?;
        let head = LogHead { generation, first_record, image: Some(hash) };
        let head_frame = frame_of(&self.key.seal(0, &head.plain()));
        self.wrote("put the image in place", self.files.rename(&tmp, &name))?;
        self.wrote("write the fresh journal", self.files.write_new(JOURNAL_TMP, &head_frame))?;
        let renamed = self.files.rename(JOURNAL_TMP, JOURNAL_FILE);
        self.wrote("put the fresh journal in place", renamed)?;
        *hold(&self.head) = Head::Image(head);
        self.log_bytes.store(0, Ordering::SeqCst);
        self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        Ok(kept_bytes)
    }
}
