//! Large bytes that arrive a piece at a time, before their hash is known.
//!
//! Each open upload holds at most one block of [`BLOB_CHUNK_SIZE`] plain bytes in memory. Every block before it lies
//! in `blobs/u_<upload id>.tmp`, sealed under a number of the upload's own. At the end the blocks are opened one at a
//! time, sealed again under the numbers of their final hash and written as [`BlobFiles::stage`] would have written
//! the whole. The name of the temporary file ends in `.tmp`, so [`BlobFiles::sweep`] removes what a crash left.

use super::*;
use core_base::Id;
use core_rows::store::BlobUploadFinished;
use sha2::{Digest, Sha256};

/// The number block `idx` of an upload is sealed under while its final hash is not known.
fn upload_chunk_piece(upload_id: &Id, idx: u32) -> u64 {
    let digest = FileHasher::new()
        .update(b"oneiron.store.blob.upload.v1")
        .update(upload_id.as_bytes())
        .update(&idx.to_le_bytes())
        .finish();
    u64::from_le_bytes(digest[..8].try_into().unwrap())
}

pub(crate) fn no_such_upload() -> Refusal {
    Refusal::new(STAGING_NOT_WRITTEN, "no such upload of large bytes is open")
}

pub(crate) fn upload_already_open() -> Refusal {
    Refusal::new(
        STAGING_NOT_WRITTEN,
        "an upload of large bytes with this id is open already",
    )
}

/// How far one upload is: both digests and the length of the bytes taken so far, and when it was last asked for.
/// The same for every engine.
pub(crate) struct UploadProgress {
    blake3: FileHasher,
    sha256: Sha256,
    total_bytes: u64,
    last_touched_ms: u64,
}

impl UploadProgress {
    pub fn new(now_ms: u64) -> UploadProgress {
        UploadProgress {
            blake3: FileHasher::new(),
            sha256: Sha256::new(),
            total_bytes: 0,
            last_touched_ms: now_ms,
        }
    }

    pub fn offset(&self) -> u64 {
        self.total_bytes
    }

    /// Refused unless `offset` is exactly where the upload stands.
    pub fn check_offset(&self, offset: u64) -> Result<(), Refusal> {
        if offset == self.total_bytes {
            return Ok(());
        }
        let why = format!(
            "the upload of large bytes stands at byte {}, and the piece begins at byte {offset}",
            self.total_bytes
        );
        Err(Refusal::new(STAGING_NOT_WRITTEN, why))
    }

    /// Counts `chunk` as taken and gives the new offset.
    pub fn take(&mut self, chunk: &[u8], now_ms: u64) -> u64 {
        self.blake3.update(chunk);
        self.sha256.update(chunk);
        self.total_bytes += chunk.len() as u64;
        self.last_touched_ms = now_ms;
        self.total_bytes
    }

    pub fn expired(&self, now_ms: u64, ttl_ms: u64) -> bool {
        now_ms.saturating_sub(self.last_touched_ms) >= ttl_ms
    }

    pub fn finish(self) -> BlobUploadFinished {
        BlobUploadFinished {
            hash: BlobHash(self.blake3.finish()),
            bytes: self.total_bytes,
            sha256: self.sha256.finalize().into(),
        }
    }
}

/// One open upload of [`BlobFiles`].
pub(super) struct BlobUploadSession {
    progress: UploadProgress,
    /// The bytes after the last block on the disk, at most one block. A full block waits here until a byte follows
    /// it: an upload that ends with it has one piece, and [`BlobFiles::stage`] writes that.
    pending_tail: Vec<u8>,
    /// The plain hash of each block on the disk.
    chunk_hashes: Vec<[u8; 32]>,
    on_disk_chunks: u32,
    /// The length of each sealed block on the disk (0: none yet).
    sealed_chunk_len: usize,
}

impl BlobUploadSession {
    fn new(now_ms: u64) -> BlobUploadSession {
        BlobUploadSession {
            progress: UploadProgress::new(now_ms),
            pending_tail: Vec::new(),
            chunk_hashes: Vec::new(),
            on_disk_chunks: 0,
            sealed_chunk_len: 0,
        }
    }
}

impl BlobFiles {
    fn upload_name(upload_id: &Id) -> String {
        format!("{BLOB_FOLDER}/u_{}.tmp", upload_id.to_hex())
    }

    pub fn begin_upload(&self, upload_id: Id, now_ms: u64) -> Result<(), Refusal> {
        let mut uploads = crate::engine::hold(&self.uploads);
        if uploads.contains_key(&upload_id) {
            return Err(upload_already_open());
        }
        uploads.insert(upload_id, BlobUploadSession::new(now_ms));
        Ok(())
    }

    /// Takes the next bytes of an upload and gives the offset after them. At another offset nothing changes. A write
    /// that fails ends the upload and removes its file.
    pub fn append_upload(
        &self,
        upload_id: Id,
        offset: u64,
        chunk: &[u8],
        now_ms: u64,
    ) -> Result<u64, Refusal> {
        let mut uploads = crate::engine::hold(&self.uploads);
        let session = uploads.get_mut(&upload_id).ok_or_else(no_such_upload)?;
        session.progress.check_offset(offset)?;
        match self.write_blocks(&upload_id, session, chunk) {
            Ok(()) => Ok(session.progress.take(chunk, now_ms)),
            Err(failed) => {
                uploads.remove(&upload_id);
                // No row can name this file, so the store goes on also when it stays: the next open sweeps it.
                self.files
                    .remove(&Self::upload_name(&upload_id))
                    .map_err(|_| io("write an upload of large bytes", failed.kind().into()))?;
                let why = format!(
                    "an upload of large bytes could not be written to the disk ({}); nothing of it is kept",
                    failed.kind()
                );
                Err(Refusal::new(STAGING_NOT_WRITTEN, why))
            }
        }
    }

    /// Puts `chunk` after the pending bytes and writes each block that a byte follows.
    fn write_blocks(
        &self,
        upload_id: &Id,
        session: &mut BlobUploadSession,
        mut chunk: &[u8],
    ) -> io::Result<()> {
        let name = Self::upload_name(upload_id);
        let mut appended = false;
        while session.pending_tail.len() + chunk.len() > BLOB_CHUNK_SIZE {
            let (fill, rest) = chunk.split_at(BLOB_CHUNK_SIZE - session.pending_tail.len());
            session.pending_tail.extend_from_slice(fill);
            chunk = rest;
            let idx = session.on_disk_chunks;
            let sealed = self
                .key
                .seal(upload_chunk_piece(upload_id, idx), &session.pending_tail);
            if idx == 0 {
                session.sealed_chunk_len = sealed.len();
                self.files.write_new(&name, &sealed)?;
            } else {
                same_length(&sealed, session.sealed_chunk_len)?;
                self.files.append(&name, &sealed)?;
                appended = true;
            }
            session.chunk_hashes.push(file_hash(&session.pending_tail));
            session.on_disk_chunks = idx.checked_add(1).ok_or(ErrorKind::FileTooLarge)?;
            session.pending_tail.clear();
        }
        session.pending_tail.extend_from_slice(chunk);
        if appended {
            self.files.flush(&name)
        } else {
            Ok(())
        }
    }

    /// Where the upload stands; `None` when it is not open.
    pub fn upload_offset(&self, upload_id: Id) -> Option<u64> {
        crate::engine::hold(&self.uploads)
            .get(&upload_id)
            .map(|session| session.progress.offset())
    }

    /// Ends the upload and keeps its bytes under their hash, as [`BlobFiles::stage`] does; bytes already kept (here,
    /// or where `already_exists` says) are not written again. The upload is over on every path. The refusals are
    /// those of [`BlobFiles::stage`].
    pub fn finish_upload(
        &self,
        upload_id: Id,
        already_exists: impl Fn(&BlobHash) -> Result<bool, Refusal>,
    ) -> Result<BlobUploadFinished, Refusal> {
        let session = crate::engine::hold(&self.uploads)
            .remove(&upload_id)
            .ok_or_else(no_such_upload)?;
        let BlobUploadSession {
            progress,
            pending_tail,
            chunk_hashes,
            on_disk_chunks,
            sealed_chunk_len,
        } = session;
        let done = progress.finish();
        let upload_file = Self::upload_name(&upload_id);
        let exists = match self.has_checked(&done.hash) {
            Ok(true) => true,
            Ok(false) => match already_exists(&done.hash) {
                Ok(found) => found,
                Err(failed) => {
                    if on_disk_chunks > 0 {
                        let _ = self.files.remove(&upload_file);
                    }
                    return Err(failed);
                }
            },
            Err(failed) => {
                if on_disk_chunks > 0 {
                    let _ = self.files.remove(&upload_file);
                }
                return Err(failed);
            }
        };
        if !exists {
            if on_disk_chunks == 0 {
                self.stage(&done.hash, &pending_tail)?;
            } else {
                let blocks = UploadedBlocks {
                    upload_id,
                    pending_tail,
                    chunk_hashes,
                    on_disk_chunks,
                    sealed_chunk_len,
                };
                let mut renamed = false;
                self.stage_blocks(&done, blocks, &mut renamed).map_err(|failed| {
                    let name = Self::name(&done.hash);
                    // Only unlink the committed hash file if this attempt actually published it via rename
                    // after proving it was absent; never unlink a pre-existing committed blob on failure.
                    let mut removed = vec![
                        self.files.remove(&format!("{name}.tmp")),
                        self.files.remove(&upload_file),
                    ];
                    if renamed {
                        removed.push(self.files.remove(&name));
                    }
                    if removed.iter().all(Result::is_ok) {
                        Refusal::new(STAGING_NOT_WRITTEN, format!("large bytes could not be staged on the disk ({}); nothing of them is kept", failed.why))
                    } else {
                        failed
                    }
                })?;
            }
        }
        if on_disk_chunks > 0 {
            // The bytes are kept under their hash. A file of the upload that stays is swept by the next open.
            let _ = self.files.remove(&upload_file);
        }
        Ok(done)
    }

    /// Writes the chunked file of a whole upload of more than one block, one block at a time.
    fn stage_blocks(
        &self,
        done: &BlobUploadFinished,
        blocks: UploadedBlocks,
        renamed: &mut bool,
    ) -> Result<(), Refusal> {
        let UploadedBlocks {
            upload_id,
            pending_tail,
            mut chunk_hashes,
            on_disk_chunks,
            sealed_chunk_len,
        } = blocks;
        let hash = &done.hash;
        let unsealed = || {
            Refusal::new(
                STAGING_NOT_WRITTEN,
                "the large bytes cannot be sealed in chunks",
            )
        };
        let overhead = sealed_chunk_len
            .checked_sub(BLOB_CHUNK_SIZE)
            .ok_or_else(unsealed)?;
        if !pending_tail.is_empty() {
            chunk_hashes.push(file_hash(&pending_tail));
        }
        let header = ChunkedBlobHeader {
            version: 1,
            blob_hash: hash.0,
            total_len: done.bytes,
            chunk_size: BLOB_CHUNK_SIZE as u32,
            aead_overhead: overhead.try_into().map_err(|_| unsealed())?,
            chunk_hashes,
        };
        let header_bytes = postcard::to_allocvec(&header).map_err(|_| unsealed())?;
        let sealed_header = self.key.seal(blob_piece(hash), &header_bytes);
        let header_len = u32::try_from(sealed_header.len()).map_err(|_| unsealed())?;

        let upload_file = Self::upload_name(&upload_id);
        let name = Self::name(hash);
        let tmp = format!("{name}.tmp");
        self.files
            .stream_new_beside(&tmp, &mut [], &mut |out, _| {
                out.write_all(CHUNKED_BLOB_MAGIC)?;
                out.write_all(&header_len.to_le_bytes())?;
                out.write_all(&sealed_header)?;
                for idx in 0..on_disk_chunks {
                    let from = u64::from(idx) * sealed_chunk_len as u64;
                    let sealed = self
                        .files
                        .read_at(&upload_file, from, sealed_chunk_len)?
                        .ok_or(ErrorKind::NotFound)?;
                    let plain = self
                        .key
                        .open(upload_chunk_piece(&upload_id, idx), &sealed)
                        .filter(|plain| file_hash(plain) == header.chunk_hashes[idx as usize])
                        .ok_or(ErrorKind::InvalidData)?;
                    let sealed = self.key.seal(chunk_piece(hash, idx), &plain);
                    same_length(&sealed, sealed_chunk_len)?;
                    out.write_all(&sealed)?;
                }
                if !pending_tail.is_empty() {
                    let sealed = self
                        .key
                        .seal(chunk_piece(hash, on_disk_chunks), &pending_tail);
                    same_length(&sealed, pending_tail.len() + overhead)?;
                    out.write_all(&sealed)?;
                }
                Ok(())
            })
            .map_err(|e| io("write a file", e))?;
        self.files
            .rename(&tmp, &name)
            .map_err(|e| io("rename a file", e))?;
        *renamed = true;
        self.files
            .flush_folder(BLOB_FOLDER)
            .map_err(|e| io("flush the store's folder", e))
    }

    /// Ends the upload and removes its file. False when it is not open.
    pub fn cancel_upload(&self, upload_id: Id) -> Result<bool, Refusal> {
        let session = crate::engine::hold(&self.uploads).remove(&upload_id);
        session.map_or(Ok(false), |session| {
            self.remove_upload(&upload_id, &session).map(|()| true)
        })
    }

    fn remove_upload(&self, upload_id: &Id, session: &BlobUploadSession) -> Result<(), Refusal> {
        if session.on_disk_chunks == 0 {
            return Ok(());
        }
        self.files
            .remove(&Self::upload_name(upload_id))
            .map_err(|e| io("remove an upload of large bytes", e))
    }

    /// Ends every upload nobody asked for in the last `ttl_ms`, and gives how many. All of them end also when a file
    /// cannot be removed; the first such failure is then the refusal.
    pub fn sweep_expired_uploads(&self, now_ms: u64, ttl_ms: u64) -> Result<usize, Refusal> {
        let expired: BTreeMap<Id, BlobUploadSession> = crate::engine::hold(&self.uploads)
            .extract_if(.., |_, session| session.progress.expired(now_ms, ttl_ms))
            .collect();
        let mut removed = Ok(());
        for (upload_id, session) in &expired {
            removed = removed.and(self.remove_upload(upload_id, session));
        }
        removed.map(|()| expired.len())
    }

    /// Ends every upload: the store closes. A file that stays is swept by the next open.
    pub fn cancel_all_uploads(&self) {
        for (upload_id, session) in std::mem::take(&mut *crate::engine::hold(&self.uploads)) {
            let _ = self.remove_upload(&upload_id, &session);
        }
    }
}

/// The parts of a whole upload of more than one block.
struct UploadedBlocks {
    upload_id: Id,
    pending_tail: Vec<u8>,
    chunk_hashes: Vec<[u8; 32]>,
    on_disk_chunks: u32,
    sealed_chunk_len: usize,
}

/// Every block is found by its number alone, so each seal must add the same length.
fn same_length(sealed: &[u8], expected: usize) -> io::Result<()> {
    if sealed.len() == expected {
        Ok(())
    } else {
        Err(io::Error::other("a sealed block has another length"))
    }
}
