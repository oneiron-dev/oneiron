// PORTED FROM crates/oneiron-fingerprint/src/lib.rs @ fc850abbb26
//! The running forms of the two hashes: [`Fingerprinter`] for an id whose parts one slice cannot
//! hold, [`FileHasher`] for a body that arrives in pieces.

use super::{CanonicalBytesError, Id, Purpose, canonical_bytes};

/// A running fingerprint, for a layout that one slice cannot hold: a list, an optional field, a
/// nested record. [`Fingerprinter::finish`] is [`Id::of`] over the parts written, in order.
///
/// Every write is a framed part. There is no write without a length, so two different lists of
/// parts never give one byte stream. A list writes its count first ([`Fingerprinter::u64`]); an
/// optional field writes its presence first ([`Fingerprinter::flag`]).
///
/// The parts are kept until `finish`, because the rule hashes their count before them: a body of
/// many bytes goes in as its [`file_hash`](super::file_hash), not as itself.
// CHOICE[running-keeps-parts]: the old running hasher fed BLAKE3 as it went; rule 1 needs the count
// first, so this one keeps the parts and calls `Id::of`. The rule stays written in one place.
#[derive(Clone)]
pub struct Fingerprinter {
    purpose: Purpose,
    parts: Vec<Vec<u8>>,
}

impl Fingerprinter {
    pub fn new(purpose: Purpose) -> Self {
        Fingerprinter { purpose, parts: Vec::new() }
    }

    /// One part: these bytes, framed by the rule with their length.
    pub fn part(&mut self, bytes: &[u8]) -> &mut Self {
        self.parts.push(bytes.to_vec());
        self
    }

    /// A number, as one part of its 8 little-endian bytes.
    pub fn u64(&mut self, value: u64) -> &mut Self {
        self.part(&value.to_le_bytes())
    }

    /// A flag, as one part of one byte (0 or 1).
    pub fn flag(&mut self, value: bool) -> &mut Self {
        self.part(&[u8::from(value)])
    }

    /// A typed value, as one part of its [`canonical_bytes`].
    ///
    /// # Errors
    /// [`CanonicalBytesError`] when the value has no canonical bytes; nothing is written then.
    pub fn record<T: serde::Serialize + ?Sized>(&mut self, record: &T) -> Result<&mut Self, CanonicalBytesError> {
        let bytes = canonical_bytes(record)?;
        self.parts.push(bytes);
        Ok(self)
    }

    pub fn finish(&self) -> Id {
        let parts: Vec<&[u8]> = self.parts.iter().map(Vec::as_slice).collect();
        Id::of(self.purpose, &parts)
    }
}

/// A running [`file_hash`](super::file_hash), for a body that arrives in pieces. Equals
/// `file_hash` over the concatenated pieces: plain BLAKE3 with no purpose, so an outside tool
/// (`b3sum`) can check it. It gives 32 bytes, never an [`Id`]: the type keeps the two apart.
// CHOICE[file-hasher-name]: the old names were `ContentHash` and `ContentHasher`; the trial's seam is
// `file_hash`, so the running form carries the same word and gives the same 32 bytes.
#[derive(Clone, Default)]
pub struct FileHasher(blake3::Hasher);

impl FileHasher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, bytes: &[u8]) -> &mut Self {
        self.0.update(bytes);
        self
    }

    pub fn finish(&self) -> [u8; 32] {
        *self.0.finalize().as_bytes()
    }
}

impl std::io::Write for FileHasher {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
