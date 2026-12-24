//! A folder of before format 8: one image of the whole state, `oneiron.image.<generation>`,
//! that the head of its journal names by its hash.
//!
//! Such a folder opens once by the reader of that form, here: the image is read whole into
//! memory, as every open of it was, and the journal after it is applied. The moment then
//! stands on no file yet, and its first compaction is its carrying over: everything in memory
//! is written as the first file of pages, the fresh journal's head names the list, and the old
//! image goes once that head is in place. Stopped before the head's rename, the folder opens by
//! this reader again; after it, by the list.

use crate::engine::{Counted, LogHead, Opening, image_piece};
use crate::files::{StoreFiles, io};
use crate::journal::{FRAME_HEAD, compression, damaged, length_check};
use core_base::fingerprint::FileHasher;
use core_base::register::Refusal;
use core_secret::FileKey;
use std::io::{ErrorKind, Read};

pub(crate) const IMAGE_PREFIX: &str = "oneiron.image.";

pub(crate) fn image_file(generation: u64) -> String {
    format!("{IMAGE_PREFIX}{generation}")
}

/// True when some image file (not a temporary one) is in the folder.
pub(crate) fn has_image(files: &dyn StoreFiles) -> Result<bool, Refusal> {
    let names = files
        .list("")
        .map_err(|e| io("list the store's folder", e))?;
    let image = |name: &String| name.starts_with(IMAGE_PREFIX) && !name.ends_with(".tmp");
    Ok(names.iter().any(image))
}

/// The image the head names, if it names one, handed to `opening` as it is read: one whole
/// frame whose sealed bytes have the hash the head holds, opened under the generation's own
/// number. Gives its bytes as kept. The seal holds each part before it is read; the hash is
/// known at the end, so nothing is made of an image that is not the one.
pub(crate) fn image(
    files: &dyn StoreFiles,
    key: &FileKey,
    head: &LogHead,
    opening: &mut Opening<'_>,
) -> Result<u64, Refusal> {
    let Some(hash) = head.image else {
        return Ok(0);
    };
    let generation = head.generation;
    let read = files.read_in_blocks(&image_file(generation));
    let Some(mut file) = read.map_err(|e| io("read the image", e))? else {
        let why = format!("the image {generation} that the journal follows is missing");
        return Err(damaged(why));
    };
    let not_the_one = || {
        damaged(format!(
            "the image {generation} is not the one the journal names"
        ))
    };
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
    let mut sealed = Sealed {
        file,
        left: length,
        hash: FileHasher::new(),
        failed: None,
    };
    let opened = key.open_stream(image_piece(generation), length, &mut sealed);
    let mut kept = Counted {
        from: opened,
        bytes: 0,
    };
    let does_not_open = |e| {
        damaged(format!(
            "the image {generation} does not open under its own number ({e})"
        ))
    };
    let read = compression::stored_stream(&mut kept)
        .map_err(does_not_open)
        .and_then(|mut plain| opening.image(generation, &mut plain));
    let kept_bytes = kept.bytes;
    drop(kept);
    if let Some(e) = sealed.failed.take() {
        return Err(io("read the image", e));
    }
    read?;
    let ends = sealed
        .file
        .read(&mut [0])
        .map_err(|e| io("read the image", e))?
        == 0;
    if !ends || sealed.left > 0 || sealed.hash.finish() != hash {
        return Err(not_the_one());
    }
    Ok(kept_bytes)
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
