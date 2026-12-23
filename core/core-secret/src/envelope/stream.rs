//! File pieces use the same framing, associated data, and hedged randomness as `seal_parts`.
//!
//! Streaming-start boundary: `first_draw` is drawn from the entropy source at stream start (failing
//! closed before `produce` runs) and `key_ctx` commits the sealing key once. Part 0 commits
//! `seal_id` and its AEAD salt/nonce once chunk 0 (up to `MAX_PLAINTEXT_LEN` bytes) finishes,
//! mixing `(first_draw, machine_secret, header/purpose, key, piece, total_len, parts, chunk_0)`.
//! Every subsequent part `i >= 1` draws a fresh 32-byte draw and mixes it with the same
//! stream-start fields, `seal_id`, `part_index = i`, and `chunk_i`.

#[cfg(test)]
mod tests;

use super::hedge::{self, KeyContext, PartContext};
use super::{ENVELOPE_FORMAT, SEAL_ID_LEN, associated_data, open_part, under_a_key};
use crate::keystore::PURPOSE_FILE_PIECE;
use leaf_crypto::{Kek, MAX_PLAINTEXT_LEN, ONEV_HEADER_PREFIX_MAX, SealKey, TAG_LEN};
use rand_core::TryCryptoRng;
use std::io::{self, Read, Write};
use zeroize::Zeroizing;

pub(crate) fn seal(
    key: &[u8; 32],
    piece: u64,
    len: usize,
    out: &mut dyn Write,
    produce: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    source: &mut (impl TryCryptoRng + ?Sized),
) -> io::Result<()> {
    let machine_secret =
        hedge::machine_secret().map_err(|_| io::Error::other("no machine secret"))?;
    let first_draw = hedge::draw_raw(source).map_err(|_| io::Error::other("no seal draw"))?;
    let kek = Kek::from_bytes_ref(key);
    let key_ctx = KeyContext::symmetric(key);
    let mut writer = Parts {
        out,
        source,
        machine_secret,
        first_draw: Some(first_draw),
        key: kek,
        key_ctx,
        id: [0; SEAL_ID_LEN],
        binding: piece.to_le_bytes(),
        plain_len: len,
        part: 0,
        parts: len.div_ceil(MAX_PLAINTEXT_LEN).max(1),
        remaining: len,
        buf: Zeroizing::new(Vec::with_capacity(len.min(MAX_PLAINTEXT_LEN) + TAG_LEN)),
    };
    produce(&mut writer)?;
    if writer.remaining != 0 {
        return Err(io::Error::other("short file piece"));
    }
    // An empty piece also has one authenticated part.
    writer.finish_part()
}

struct Parts<'a, R: ?Sized> {
    out: &'a mut dyn Write,
    source: &'a mut R,
    machine_secret: &'static [u8; 32],
    first_draw: Option<Zeroizing<[u8; 32]>>,
    key: Kek,
    key_ctx: KeyContext,
    id: [u8; SEAL_ID_LEN],
    binding: [u8; 8],
    plain_len: usize,
    part: usize,
    parts: usize,
    remaining: usize,
    buf: Zeroizing<Vec<u8>>,
}

impl<R: TryCryptoRng + ?Sized> Parts<'_, R> {
    fn finish_part(&mut self) -> io::Result<()> {
        let params = under_a_key();
        let draw = match self.first_draw.take() {
            Some(first) => first,
            None => hedge::draw_raw(self.source).map_err(|_| io::Error::other("no part draw"))?,
        };
        let ctx = PartContext {
            params: &params,
            key: &self.key_ctx,
            purpose: PURPOSE_FILE_PIECE,
            binding: &self.binding,
            plain_len: self.plain_len,
            part_index: self.part,
            part_count: self.parts,
            seal_id: if self.part == 0 { &[] } else { &self.id[..] },
            chunk: &self.buf,
        };
        let mut rng = hedge::HedgedRng::for_part_from_draw(*draw, self.machine_secret, &ctx);
        drop(draw);
        if self.part == 0 {
            rand_core::TryRng::try_fill_bytes(&mut rng, &mut self.id)
                .map_err(|_| io::Error::other("no seal id"))?;
            self.out.write_all(&[ENVELOPE_FORMAT])?;
            self.out.write_all(&self.id)?;
        }
        let aad = associated_data(
            &self.id,
            PURPOSE_FILE_PIECE,
            &self.binding,
            self.part,
            self.parts,
        );
        let sealed = hedge::seal_part_in_place(
            &params,
            SealKey::SymmetricKek(&self.key),
            std::mem::take(&mut *self.buf),
            &aad,
            &mut rng,
        )
        .map_err(|_| io::Error::other("could not seal file part"))?;
        let len = u32::try_from(sealed.len()).expect("a part fits a u32");
        self.out.write_all(&len.to_le_bytes())?;
        sealed.write_to(&mut self.out)?;
        *self.buf = sealed.recycle();
        self.part += 1;
        Ok(())
    }
}

impl<R: TryCryptoRng + ?Sized> Write for Parts<'_, R> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(io::Error::other("file piece exceeds its declared length"));
        }
        if self.buf.len() == MAX_PLAINTEXT_LEN && !bytes.is_empty() {
            self.finish_part()?;
        }
        let n = bytes.len().min(MAX_PLAINTEXT_LEN - self.buf.len());
        self.buf.extend_from_slice(&bytes[..n]);
        self.remaining -= n;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        // Only the producer's end can close a short part.
        self.out.flush()
    }
}

/// The plain bytes of one sealed piece, opened a part at a time as they are read: what `open_with` gives for the same
/// bytes, and an error where it gives `None`. Bytes of a part are handed out only once the whole part is authenticated
/// under its number and the number of the parts. A caller that stops before the end has not learned that the piece ends
/// there.
pub(crate) struct Opened<R> {
    from: R,
    key: Kek,
    binding: [u8; 8],
    /// The sealed bytes not yet read.
    left: usize,
    /// The id of the seal, then the parts it says it has: known once the first part's frame is.
    id: Option<[u8; SEAL_ID_LEN]>,
    part: usize,
    parts: Option<usize>,
    frame: Vec<u8>,
    plain: Zeroizing<Vec<u8>>,
    at: usize,
}

/// The piece `piece`, sealed in the next `len` bytes of `from`.
pub(crate) fn open<R: Read>(key: &[u8; 32], piece: u64, len: usize, from: R) -> Opened<R> {
    Opened {
        from,
        key: Kek::from_bytes_ref(key),
        binding: piece.to_le_bytes(),
        left: len,
        id: None,
        part: 0,
        parts: None,
        frame: Vec::new(),
        plain: Zeroizing::default(),
        at: 0,
    }
}

impl<R: Read> Opened<R> {
    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        self.left = self.left.checked_sub(N).ok_or_else(does_not_open)?;
        let mut bytes = [0; N];
        self.from.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    fn next_part(&mut self) -> io::Result<()> {
        let id = match self.id {
            Some(id) => id,
            None => {
                let [format] = self.take()?;
                if format != ENVELOPE_FORMAT {
                    return Err(does_not_open());
                }
                let id = self.take()?;
                *self.id.insert(id)
            }
        };
        let framed = self.left;
        let len = u32::from_le_bytes(self.take()?) as usize;
        let longest = ONEV_HEADER_PREFIX_MAX + MAX_PLAINTEXT_LEN + TAG_LEN;
        if len == 0 || len > longest || len > self.left {
            return Err(does_not_open());
        }
        // Every part but the last is as long as the first, so its frame says how many there are. A wrong count opens
        // no part: the count is authenticated in each.
        let parts = *self.parts.get_or_insert_with(|| framed.div_ceil(4 + len));
        self.frame.resize(len, 0);
        self.from.read_exact(&mut self.frame)?;
        self.left -= len;
        let aad = associated_data(&id, PURPOSE_FILE_PIECE, &self.binding, self.part, parts);
        self.plain = open_part(&self.key, &self.frame, &aad).ok_or_else(does_not_open)?;
        self.at = 0;
        self.part += 1;
        if (self.left == 0) == (self.part == parts) { Ok(()) } else { Err(does_not_open()) }
    }
}

fn does_not_open() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the sealed bytes do not open")
}

impl<R: Read> Read for Opened<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.at == self.plain.len() {
            if out.is_empty() || (self.left == 0 && self.part > 0) {
                return Ok(0);
            }
            self.next_part()?;
        }
        let n = out.len().min(self.plain.len() - self.at);
        out[..n].copy_from_slice(&self.plain[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
