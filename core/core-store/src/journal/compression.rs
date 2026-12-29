//! What the file key seals for a record or an image: its stored form as it is, or
//! compressed first (the Setting `store.compression`, which the Gate reads and hands in).
//! Sealed bytes look random, so they can only be made smaller before the seal.
//!
//! The first byte under the seal says which of the two it is. Every record and every
//! image says it for itself: one journal may hold both, and a store written before there
//! was compression opens as it always did.
//! - [`FORM_V1`]: the stored form, byte for byte what it was before compression.
//! - [`COMPRESSED`]: one zstd frame of the stored form, whose header names the length it
//!   decompresses to.
//!
//! The frame on the disk around the seal is the same for both, so a cut or damaged one is
//! told by the same checks (`super::frame_at`, then the key). Bytes the key opens and that
//! do not decompress to exactly the length they name were written so by a holder of the
//! key, not by a crash: they refuse the open, and are never cut away as a torn tail.

use core_rows::form::FORM_V1;
use std::borrow::Cow;
use std::io::{self, BufWriter, Read, Write};
use zstd::stream::read::Decoder;
use zstd::stream::write::Encoder;

/// The first byte of compressed bytes. The versions of the stored form count up from 1;
/// this counts down from the top, so the two never meet.
pub(super) const COMPRESSED: u8 = 0xff;
const _: () = assert!(COMPRESSED != FORM_V1);

/// zstd's level (`NOTES.md` has the numbers it was chosen by).
const LEVEL: i32 = 3;

/// The encoder is handed whole blocks of zstd's own size, never the few bytes at a time
/// that the image's writer gives.
const BLOCK: usize = 128 * 1024;

/// No header of a zstd frame is longer (`ZSTD_FRAMEHEADERSIZE_MAX`).
const FRAME_HEADER_MOST: u64 = 18;

/// Below this record size, skip the scratch buffer and zstd call even when compression is on.
pub(super) const MIN_COMPRESS_BYTES: usize = 512;

/// What is sealed for the stored form `plain`: try compression for records at or above the
/// floor when requested, keeping the compressed form only if it is smaller.
pub(super) fn to_seal(plain: &[u8], compress: bool) -> Cow<'_, [u8]> {
    if !compress || plain.len() < MIN_COMPRESS_BYTES {
        return Cow::Borrowed(plain);
    }
    match compressed(plain) {
        Some(smaller) => Cow::Owned(smaller),
        None => Cow::Borrowed(plain),
    }
}

/// The compressed form of `plain`, or `None` when it is not smaller: it is given one byte
/// less room than `plain` takes.
fn compressed(plain: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0; plain.len().saturating_sub(1)];
    let (first, room) = out.split_first_mut()?;
    *first = COMPRESSED;
    let len = zstd::bulk::compress_to_buffer(plain, room, LEVEL).ok()?;
    out.truncate(1 + len);
    Some(out)
}

thread_local! {
    static RECORD_DECOMPRESSOR: std::cell::RefCell<Option<zstd::bulk::Decompressor<'static>>> =
        const { std::cell::RefCell::new(None) };
}

/// The stored form in what the key opened. `None` when it says it is compressed and does
/// not decompress to exactly the length it names. Any other first byte is left to the
/// reader of the stored form, which refuses a version it does not know.
pub(crate) fn stored_form(opened: Vec<u8>) -> Option<Vec<u8>> {
    let Some((&COMPRESSED, frame)) = opened.split_first() else {
        return Some(opened);
    };
    let len = zstd::zstd_safe::get_frame_content_size(frame).ok()??;
    let len = usize::try_from(len).ok()?;
    let mut plain = Vec::new();
    // A length no memory can hold is refused here and never aborts the process.
    plain.try_reserve_exact(len).ok()?;
    let read = RECORD_DECOMPRESSOR.with(|cell| {
        let mut slot = cell.borrow_mut();
        let decoder = match slot.as_mut() {
            Some(decoder) => decoder,
            None => slot.insert(zstd::bulk::Decompressor::new().ok()?),
        };
        decoder.decompress_to_buffer(frame, &mut plain).ok()
    })?;
    (read == len).then_some(plain)
}

/// The stored form in the bytes the key opens, as they come: what [`stored_form`] gives, never held whole. A frame that
/// does not decompress to exactly the length it names fails the read.
pub(crate) fn stored_stream<'r>(mut opened: impl Read + 'r) -> io::Result<Box<dyn Read + 'r>> {
    let mut first = [0; 1];
    let n = opened.read(&mut first)?;
    if first[..n] != [COMPRESSED] {
        return Ok(Box::new(io::Cursor::new(first).take(n as u64).chain(opened)));
    }
    let mut head = Vec::new();
    opened.by_ref().take(FRAME_HEADER_MOST).read_to_end(&mut head)?;
    // The decoder holds a frame to the length it names; one that names none is not one this store wrote.
    if !matches!(zstd::zstd_safe::get_frame_content_size(&head), Ok(Some(_))) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a compressed frame names no length"));
    }
    Ok(Box::new(Decoder::new(io::Cursor::new(head).chain(opened))?))
}

/// Writes the compressed form of the `plain_len` bytes that `produce` writes, and gives its
/// length. It holds a few blocks at a time, never the whole. The same bytes always compress
/// to the same bytes, so a call that only counts tells the length that the next one writes.
/// A `produce` that writes another number of bytes than `plain_len` is an error.
pub(super) fn compress_into(
    out: &mut dyn Write,
    plain_len: usize,
    produce: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<usize> {
    let mut out = Counted { out, len: 0 };
    out.write_all(&[COMPRESSED])?;
    let mut encoder = Encoder::new(&mut out, LEVEL)?;
    encoder.set_pledged_src_size(Some(plain_len as u64))?;
    let mut blocks = BufWriter::with_capacity(BLOCK, encoder);
    produce(&mut blocks)?;
    let encoder = blocks.into_inner().map_err(|e| e.into_error())?;
    encoder.finish()?;
    Ok(out.len)
}

struct Counted<'a> {
    out: &'a mut dyn Write,
    len: usize,
}

impl Write for Counted<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let n = self.out.write(bytes)?;
        self.len += n;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}
