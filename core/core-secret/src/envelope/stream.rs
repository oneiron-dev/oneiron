//! File pieces use the same framing and associated data as `seal_parts`.

#[cfg(test)]
mod tests;

use super::{ENVELOPE_FORMAT, SEAL_ID_LEN, associated_data, under_a_key};
use crate::keystore::PURPOSE_FILE_PIECE;
use leaf_crypto::{Envelope, Kek, MAX_PLAINTEXT_LEN, SealKey, TAG_LEN};
use rand_core::TryCryptoRng;
use std::io::{self, Write};
use zeroize::Zeroizing;

pub(crate) fn seal(
    key: &[u8; 32],
    piece: u64,
    len: usize,
    out: &mut dyn Write,
    produce: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    rng: &mut impl TryCryptoRng,
) -> io::Result<()> {
    let mut id = [0; SEAL_ID_LEN];
    rng.try_fill_bytes(&mut id)
        .map_err(|_| io::Error::other("no seal id"))?;
    out.write_all(&[ENVELOPE_FORMAT])?;
    out.write_all(&id)?;
    let mut writer = Parts {
        out,
        rng,
        key: Kek::from_bytes_ref(key),
        id,
        binding: piece.to_le_bytes(),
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

struct Parts<'a, R> {
    out: &'a mut dyn Write,
    rng: &'a mut R,
    key: Kek,
    id: [u8; SEAL_ID_LEN],
    binding: [u8; 8],
    part: usize,
    parts: usize,
    remaining: usize,
    buf: Zeroizing<Vec<u8>>,
}

impl<R: TryCryptoRng> Parts<'_, R> {
    fn finish_part(&mut self) -> io::Result<()> {
        let aad = associated_data(
            &self.id,
            PURPOSE_FILE_PIECE,
            &self.binding,
            self.part,
            self.parts,
        );
        let sealed = Envelope::seal_with_aad_in_place(
            &under_a_key(),
            SealKey::SymmetricKek(&self.key),
            std::mem::take(&mut *self.buf),
            &aad,
            self.rng,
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

impl<R: TryCryptoRng> Write for Parts<'_, R> {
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
