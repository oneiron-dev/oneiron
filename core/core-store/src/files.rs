//! What every engine on disk shares: the writer lock (ST-1), the format stamp (ST-4), whole-file
//! writes, and the large bytes beside the rows. The journal and the LMDB engine differ only in
//! where they keep the records and the image; these files are the same in both.

use crate::{BlobHash, words};
use core_base::register::Refusal;
use core_secret::FileKey;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) const WRITER_LOCK_FILE: &str = "oneiron.writer.lock";
pub(crate) const FORMAT_FILE: &str = "oneiron.format";
pub(crate) const BLOB_FOLDER: &str = "blobs";

/// Blobs are sealed under numbers with the top bit set; records use small numbers and images
/// numbers with bit 62 set, so the sealed bytes of one can never be taken for another.
const BLOB_PIECE_BIT: u64 = 1 << 63;

pub(crate) fn io(what: &str, e: std::io::Error) -> Refusal {
    Refusal::new(words::IO, format!("could not {what}: {}", e.kind()))
}

pub(crate) fn sync_folder(folder: &Path) -> Result<(), Refusal> {
    File::open(folder).and_then(|f| f.sync_all()).map_err(|e| io("flush the store's folder", e))
}

/// Writes a whole file under a temporary name, flushes it, and renames it into place.
pub(crate) fn write_whole(folder: &Path, name: &str, bytes: &[u8]) -> Result<(), Refusal> {
    let tmp = folder.join(format!("{name}.tmp"));
    let mut f = File::create(&tmp).map_err(|e| io("create a file", e))?;
    f.write_all(bytes).and_then(|_| f.sync_all()).map_err(|e| io("write a file", e))?;
    fs::rename(&tmp, folder.join(name)).map_err(|e| io("rename a file", e))?;
    sync_folder(folder)
}

/// The OS lock on `oneiron.writer.lock`, held for the life of the open store (ST-1).
pub(crate) struct WriterLock {
    /// Held, never read: the OS lock lives as long as this open file.
    file: File,
}

impl WriterLock {
    pub fn take(folder: &Path) -> Result<WriterLock, Refusal> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(folder.join(WRITER_LOCK_FILE))
            .map_err(|e| io("open the writer lock", e))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(Refusal::new(
                    words::WRITER_LOCKED,
                    "the writer lock of this store is held, by another process or another open store",
                ));
            }
            Err(TryLockError::Error(e)) => return Err(io("take the writer lock", e)),
        }
        // Lifted rule (writer_lease.rs): the OS lock is the authority, the process number only
        // tells a person who holds it; a line left by a dead process blocks nothing.
        file.set_len(0)
            .and_then(|_| file.write_all(format!("{}\n", std::process::id()).as_bytes()))
            .map_err(|e| io("write the writer lock", e))?;
        Ok(WriterLock { file })
    }
}

impl Drop for WriterLock {
    fn drop(&mut self) {
        // The move "close" (STORE_LIFE): the writer lock goes with the open store. Unlocked
        // before the file closes, so a copy of the descriptor in a child process holds nothing.
        let _ = self.file.unlock();
    }
}

/// A build's format stamp is one line of text; checked before anything is made on disk.
pub(crate) fn check_stamp_text(format_stamp: &str) -> Result<(), Refusal> {
    if format_stamp.is_empty() || format_stamp.contains(['\n', '\r']) {
        return Err(Refusal::new(words::FORMAT_MISMATCH, "a format stamp is one line of text"));
    }
    Ok(())
}

/// ST-4: the stamp on disk is exactly `engine_format` and this build's `format_stamp`, in both
/// directions. A store with data and no stamp is refused, never stamped anew; an empty folder
/// is stamped. Conversion, if ever, belongs to an import.
pub(crate) fn check_format_stamp(folder: &Path, engine_format: &str, format_stamp: &str, has_data: bool) -> Result<(), Refusal> {
    check_stamp_text(format_stamp)?;
    let expected = format!("{engine_format}\nbuild {format_stamp}\n");
    let stamp_path = folder.join(FORMAT_FILE);
    let has_stamp = fs::exists(&stamp_path).map_err(|e| io("look for the format stamp", e))?;
    match (has_stamp, has_data) {
        (true, _) => {
            let found = fs::read(&stamp_path).map_err(|e| io("read the format stamp", e))?;
            if found != expected.as_bytes() {
                return Err(Refusal::new(
                    words::FORMAT_MISMATCH,
                    format!(
                        "the store's format stamp is {:?}; this build opens only {:?}",
                        String::from_utf8_lossy(&found).trim_end(),
                        expected.trim_end()
                    ),
                ));
            }
            Ok(())
        }
        (false, true) => Err(Refusal::new(words::FORMAT_MISMATCH, "the store has data and no format stamp")),
        (false, false) => write_whole(folder, FORMAT_FILE, expected.as_bytes()),
    }
}

fn unhex(text: &str) -> Option<BlobHash> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(BlobHash(out))
}

pub(crate) fn blob_piece(hash: &BlobHash) -> u64 {
    let mut first = [0u8; 8];
    first.copy_from_slice(&hash.0[..8]);
    u64::from_le_bytes(first) | BLOB_PIECE_BIT
}

/// Large bytes beside the rows: `blobs/<hex of the hash>`, one sealed file per BLAKE3 hash of the
/// plain bytes, the same for every engine on disk.
pub(crate) struct BlobFiles {
    folder: PathBuf,
    key: Arc<FileKey>,
}

impl BlobFiles {
    pub fn open(store_folder: &Path, key: Arc<FileKey>) -> Result<BlobFiles, Refusal> {
        let folder = store_folder.join(BLOB_FOLDER);
        fs::create_dir_all(&folder).map_err(|e| io("make the folder of large bytes", e))?;
        Ok(BlobFiles { folder, key })
    }

    fn path(&self, hash: &BlobHash) -> PathBuf {
        self.folder.join(hash.to_hex())
    }

    pub fn stage(&self, hash: &BlobHash, plain: &[u8]) -> Result<(), Refusal> {
        let sealed = self.key.seal(blob_piece(hash), plain);
        write_whole(&self.folder, &hash.to_hex(), &sealed)
    }

    pub fn has(&self, hash: &BlobHash) -> bool {
        self.path(hash).is_file()
    }

    pub fn read(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        let sealed = match fs::read(self.path(hash)) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io("read large bytes", e)),
        };
        match self.key.open(blob_piece(hash), &sealed) {
            Some(plain) if BlobHash::of(&plain) == *hash => Ok(Some(plain)),
            _ => Err(Refusal::new(words::DAMAGED, format!("the large bytes {} are damaged", &hash.to_hex()[..12]))),
        }
    }

    pub fn remove(&self, hash: &BlobHash) -> Result<(), Refusal> {
        match fs::remove_file(self.path(hash)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io("remove large bytes", e)),
        }
    }

    /// The hashes of every blob file in the folder (temporary files are not listed).
    pub fn list(&self) -> Result<Vec<BlobHash>, Refusal> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.folder).map_err(|e| io("list the large bytes", e))? {
            let entry = entry.map_err(|e| io("list the large bytes", e))?;
            if let Some(hash) = entry.file_name().to_str().and_then(unhex) {
                out.push(hash);
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn sweep(&self, in_use: &dyn Fn(&BlobHash) -> bool) -> Result<(), Refusal> {
        let entries = fs::read_dir(&self.folder).map_err(|e| io("list the large bytes", e))?;
        for entry in entries {
            let entry = entry.map_err(|e| io("list the large bytes", e))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let unused = name.ends_with(".tmp") || unhex(name).is_some_and(|h| !in_use(&h));
            if unused {
                fs::remove_file(entry.path()).map_err(|e| io("remove large bytes no row uses", e))?;
            }
        }
        sync_folder(&self.folder)
    }
}
