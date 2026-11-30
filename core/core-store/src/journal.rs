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
//! At open the image the head names is read, then the journal after it. A torn or damaged LAST
//! record is dropped and the file is cut back to the record before it; a damaged record with
//! records after it refuses the open, so nothing that was committed before it is ever dropped
//! (ST-2). A compaction writes the new image and a fresh journal under temporary names, and the
//! rename of the fresh journal over the old one is the one step that switches: before it the old
//! journal names the old image, after it the new journal names the new one. Files no head names
//! are removed at open.

use crate::engine::{CommitStep, CompactionStep, Engine, EngineFacts, LogHead, Opened, Seam, hold, image_piece};
use crate::files::{BlobFiles, WriterLock, check_format_stamp, io, sync_folder, write_whole};
use crate::{BlobHash, words};
use core_base::register::Refusal;
use core_secret::FileKey;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub(crate) const JOURNAL_FILE: &str = "oneiron.journal";
const JOURNAL_TMP: &str = "oneiron.journal.tmp";
const IMAGE_PREFIX: &str = "oneiron.image.";

/// The format of this engine's files. It is part of the stamp: a store written by another
/// engine format is refused like one of another build (ST-4). Version 2 added the image and the
/// head that names it. Version 3 (store-20): the same records replay to another feed (a put
/// under another kind is told as a delete first; a change of the kinds known is a commit that
/// puts every reader in a gap), so a folder of version 2 is refused, never read anew.
pub(crate) const ENGINE_FORMAT: &str = "core-store journal 4";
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

/// True when a bad frame at `at` is the cut-off end of the journal: it ends where the file ends,
/// or what follows is zeros (a file system that grew the file before the bytes landed).
fn is_tail(bytes: &[u8], at: usize, end: Option<usize>) -> bool {
    end == Some(bytes.len()) || bytes[at..].iter().all(|b| *b == 0)
}

fn cut_back(path: &Path, len: usize) -> Result<(), Refusal> {
    let f = OpenOptions::new().write(true).open(path).map_err(|e| io("open the journal", e))?;
    f.set_len(len as u64).and_then(|_| f.sync_all()).map_err(|e| io("cut the journal back", e))
}

fn damaged(why: impl Into<String>) -> Refusal {
    Refusal::new(words::DAMAGED, why.into())
}

pub(crate) struct JournalEngine {
    folder: PathBuf,
    key: Arc<FileKey>,
    journal: Mutex<File>,
    head: Mutex<LogHead>,
    log_bytes: AtomicU64,
    blobs: BlobFiles,
    seam: Seam,
    /// Dropped last, after the journal is closed (ST-1).
    _lock: WriterLock,
}

impl JournalEngine {
    /// Opens (or makes) the store in `folder`. Gives the engine, the image and the plain bytes
    /// of every record after it, in order, for the door to apply again.
    pub fn open(folder: &Path, key: Arc<FileKey>, format_stamp: &str) -> Result<(JournalEngine, Opened), Refusal> {
        crate::files::check_stamp_text(format_stamp)?;
        fs::create_dir_all(folder).map_err(|e| io("make the store's folder", e))?;
        let lock = WriterLock::take(folder)?;
        let journal_path = folder.join(JOURNAL_FILE);
        let has_journal = fs::exists(&journal_path).map_err(|e| io("look for the journal", e))?;
        check_format_stamp(folder, ENGINE_FORMAT, format_stamp, has_journal)?;

        let (head, head_end, records) = read_journal(folder, &journal_path, &key)?;
        let image = match head.image {
            None => None,
            Some(hash) => Some(read_image(folder, &key, head.generation, &hash)?),
        };
        remove_leftovers(folder, head.generation)?;
        let length = fs::metadata(&journal_path).map_err(|e| io("read the journal's length", e))?.len();
        let journal = OpenOptions::new().append(true).open(&journal_path).map_err(|e| io("open the journal", e))?;
        let blobs = BlobFiles::open(folder, key.clone())?;
        let engine = JournalEngine {
            folder: folder.to_path_buf(),
            key,
            journal: Mutex::new(journal),
            head: Mutex::new(head),
            log_bytes: AtomicU64::new(length.saturating_sub(head_end as u64)),
            blobs,
            seam: Seam::new(),
            _lock: lock,
        };
        Ok((engine, Opened { image, first_record: head.first_record, records }))
    }
}

/// True when some image file (not a temporary one) is in the folder.
fn has_image(folder: &Path) -> Result<bool, Refusal> {
    let entries = fs::read_dir(folder).map_err(|e| io("list the store's folder", e))?;
    for entry in entries {
        let entry = entry.map_err(|e| io("list the store's folder", e))?;
        let name = entry.file_name();
        if name.to_str().is_some_and(|n| n.starts_with(IMAGE_PREFIX) && !n.ends_with(".tmp")) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A journal whose head never landed whole holds no record: its head is written again. Only
/// the first journal of a store can be in that state (a fresh journal takes the journal's name
/// only once its head is flushed), so with an image beside it the head is damaged, not new.
fn write_first_head(folder: &Path, key: &FileKey) -> Result<(LogHead, usize, Vec<Vec<u8>>), Refusal> {
    if has_image(folder)? {
        return Err(damaged("the head of the journal is lost and an image lies beside it"));
    }
    let frame = frame_of(&key.seal(0, &LogHead::first().plain()));
    write_whole(folder, JOURNAL_FILE, &frame)?;
    Ok((LogHead::first(), frame.len(), Vec::new()))
}

/// Reads the head and every record back; writes the head of a new journal; cuts a torn tail
/// away. Gives the head, where it ends, and the plain records.
fn read_journal(folder: &Path, path: &Path, key: &FileKey) -> Result<(LogHead, usize, Vec<Vec<u8>>), Refusal> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(io("read the journal", e)),
    };
    let (head, head_end) = match frame_at(&bytes, 0) {
        Frame::Whole { sealed, end } => {
            let plain = key
                .open(0, sealed)
                .ok_or_else(|| Refusal::new(words::KEY_MISMATCH, "the key handed in does not open this store's files"))?;
            (LogHead::read(&plain).ok_or_else(|| damaged("the head of the journal cannot be read"))?, end)
        }
        Frame::Torn => return write_first_head(folder, key),
        Frame::Damaged { end } if is_tail(&bytes, 0, end) => return write_first_head(folder, key),
        Frame::Damaged { .. } => return Err(damaged("the head of the journal is damaged and records follow it")),
    };
    let mut records = Vec::new();
    let mut at = head_end;
    while at < bytes.len() {
        let number = head.first_record + records.len() as u64;
        match frame_at(&bytes, at) {
            Frame::Whole { sealed, end } => {
                let plain = key
                    .open(number, sealed)
                    .ok_or_else(|| damaged(format!("record {number} of the journal does not open under its own number")))?;
                records.push(plain);
                at = end;
            }
            Frame::Torn => {
                cut_back(path, at)?;
                break;
            }
            Frame::Damaged { end } => {
                if !is_tail(&bytes, at, end) {
                    return Err(damaged(format!("record {number} of the journal is damaged and records follow it")));
                }
                cut_back(path, at)?;
                break;
            }
        }
    }
    Ok((head, head_end, records))
}

/// Reads the image the head names: one whole frame whose sealed bytes have the hash the head
/// holds, opened under the generation's own number.
fn read_image(folder: &Path, key: &FileKey, generation: u64, hash: &[u8; 32]) -> Result<Vec<u8>, Refusal> {
    let bytes = match fs::read(folder.join(image_file(generation))) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Err(damaged(format!("the image {generation} that the journal follows is missing")));
        }
        Err(e) => return Err(io("read the image", e)),
    };
    match frame_at(&bytes, 0) {
        Frame::Whole { sealed, end } if end == bytes.len() && core_base::fingerprint::file_hash(sealed) == *hash => key
            .open(image_piece(generation), sealed)
            .ok_or_else(|| damaged(format!("the image {generation} does not open under its own number"))),
        _ => Err(damaged(format!("the image {generation} is not the one the journal names"))),
    }
}

/// Removes what an interrupted compaction left: temporary files, and images no head names.
fn remove_leftovers(folder: &Path, generation: u64) -> Result<(), Refusal> {
    let named = image_file(generation);
    let mut removed = false;
    let entries = fs::read_dir(folder).map_err(|e| io("list the store's folder", e))?;
    for entry in entries {
        let entry = entry.map_err(|e| io("list the store's folder", e))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let leftover = name == JOURNAL_TMP || (name.starts_with(IMAGE_PREFIX) && name != named);
        if leftover {
            fs::remove_file(entry.path()).map_err(|e| io("remove what a compaction left", e))?;
            removed = true;
        }
    }
    if removed { sync_folder(folder) } else { Ok(()) }
}

impl Engine for JournalEngine {
    fn append(&self, number: u64, plain: &[u8]) -> Result<(), Refusal> {
        self.seam.alive()?;
        let frame = frame_of(&self.key.seal(number, plain));
        self.seam.reached(CommitStep::Sealed)?;
        let mut file = hold(&self.journal);
        if self.seam.cuts_at(CommitStep::PartWritten) {
            // The crash point of a torn write: half the frame lands, then the process "dies".
            let _ = file.write_all(&frame[..frame.len() / 2]);
        } else if let Err(e) = file.write_all(&frame) {
            // Part of the frame may be in the file: the next open cuts it away, and until then
            // nothing more may be appended after it.
            self.seam.stop();
            return Err(io("append to the journal", e));
        }
        self.seam.reached(CommitStep::PartWritten)?;
        self.seam.reached(CommitStep::Written)?;
        if let Err(e) = file.sync_data() {
            self.seam.stop();
            return Err(io("flush the journal", e));
        }
        self.log_bytes.fetch_add(frame.len() as u64, Ordering::SeqCst);
        self.seam.reached(CommitStep::Synced)
    }

    fn compact(&self, first_record: u64, image: &[u8]) -> Result<(), Refusal> {
        self.seam.alive()?;
        // Held for the whole compaction: nothing is appended while the journal is replaced.
        let mut journal = hold(&self.journal);
        let old = *hold(&self.head);
        let generation = old.generation + 1;
        let sealed = self.key.seal(image_piece(generation), image);
        let image_frame = frame_of(&sealed);
        let head = LogHead { generation, first_record, image: Some(core_base::fingerprint::file_hash(&sealed)) };
        let head_frame = frame_of(&self.key.seal(0, &head.plain()));
        self.seam.reached(CompactionStep::ImageSealed)?;

        // Until the fresh journal takes the journal's name, a failed step leaves the old journal
        // and its image as they were: the store goes on, and the next open removes the rest.
        let name = image_file(generation);
        let tmp = self.folder.join(format!("{name}.tmp"));
        let mut file = File::create(&tmp).map_err(|e| io("create the image", e))?;
        if self.seam.cuts_at(CompactionStep::ImagePartWritten) {
            let _ = file.write_all(&image_frame[..image_frame.len() / 2]);
        } else {
            file.write_all(&image_frame).map_err(|e| io("write the image", e))?;
        }
        self.seam.reached(CompactionStep::ImagePartWritten)?;
        file.sync_all().map_err(|e| io("flush the image", e))?;
        drop(file);
        self.seam.reached(CompactionStep::ImageWritten)?;
        fs::rename(&tmp, self.folder.join(&name)).map_err(|e| io("put the image in place", e))?;
        sync_folder(&self.folder)?;
        self.seam.reached(CompactionStep::ImageInPlace)?;

        // The fresh journal is opened for appending before it takes the journal's name: the
        // handle follows the file, so no commit can land in the old journal after the switch.
        let tmp = self.folder.join(JOURNAL_TMP);
        let _ = fs::remove_file(&tmp);
        let mut fresh = OpenOptions::new().append(true).create_new(true).open(&tmp).map_err(|e| io("create the fresh journal", e))?;
        fresh.write_all(&head_frame).and_then(|_| fresh.sync_all()).map_err(|e| io("write the fresh journal", e))?;
        self.seam.reached(CompactionStep::LogWritten)?;
        fs::rename(&tmp, self.folder.join(JOURNAL_FILE)).map_err(|e| io("put the fresh journal in place", e))?;
        *journal = fresh;
        *hold(&self.head) = head;
        self.log_bytes.store(0, Ordering::SeqCst);
        if let Err(refusal) = sync_folder(&self.folder) {
            // The switch may not be on the disk: a commit appended now could be lost with it.
            self.seam.stop();
            return Err(refusal);
        }
        self.seam.reached(CompactionStep::LogInPlace)?;
        if old.generation > 0 {
            // An image left here is removed by the next open.
            let _ = fs::remove_file(self.folder.join(image_file(old.generation)));
            let _ = sync_folder(&self.folder);
        }
        self.seam.reached(CompactionStep::OldImageRemoved)
    }

    fn log_bytes(&self) -> u64 {
        self.log_bytes.load(Ordering::SeqCst)
    }

    fn stage_blob(&self, hash: &BlobHash, plain: &[u8]) -> Result<(), Refusal> {
        self.seam.alive()?;
        self.blobs.stage(hash, plain)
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
