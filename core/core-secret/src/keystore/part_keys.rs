//! Key handles per record (the encryption switch, version 2, piece 6: "A recipient's key is a
//! signed record, one per algorithm"). Machine keeps the records; this module keeps the private
//! half of every record this machine holds and gives a handle for it.
//!
//! A handle names ONE part key: the id of its algorithm and its public bytes under
//! [`PURPOSE_PART_KEY`]. It is worked out from the public half and never stored, so an open finds
//! the private half from the record a capsule names ([`Keystore::part_key`]). A part key never
//! signs: its handle is no handle of [`Keystore::sign`].
//!
//! # How a part's private key is made: a machine's receiving key
//!
//! Generation 1 of today's two parts. Both private halves come from the ONE receiving seed the
//! keystore has kept since card T26: 32 random bytes, drawn on the first ask
//! ([`Keystore::receiving_key`]). The leaf expands the seed with HKDF-SHA256 and no salt
//! (`leaf_crypto::HybridSecretKey::from_seed`): the info `core-secret.receiving_key/mlkem-1024`
//! gives 64 bytes, the FIPS 203 seed `d || z` of the ML-KEM-1024 part; the info
//! `core-secret.receiving_key/x25519` gives the 32 bytes of the X25519 part's private key.
//! Nothing is stored for these two handles: a keystore file made before key records is read and
//! written byte for byte as before. The two parts stand and fall with the one seed: whoever reads
//! it has both private halves, and neither part can be drawn again without the other changing.
//!
//! Every later generation, and every other algorithm: a key of its own. The part's provider draws
//! what it needs from the [`Draw`] its caller hands in and from nothing else (the host hands the
//! operating system's source in: `&mut |bytes| { bytes.copy_from_slice(&Keystore::random(bytes.len())); Ok(()) }`)
//! and gives the pair. The keystore keeps the private half in the provider's
//! own form (the catalogue's size of a private key: for ML-KEM-1024 the 64-byte seed, for X25519
//! its 32 bytes), sealed in the keystore file beside the other private keys. It is derived from
//! nothing: not from the receiving seed, not from another record's key. A key treated as broken
//! says nothing about the key that follows it.
//!
//! The other kinds of recipient (a recovery root, a host's key, an escrow holder, an outside
//! intake) keep no private half in a machine's keystore: this module makes no key for them.

use super::Keystore;
use crate::codec::{Reader, Writer};
use crate::envelope::ReceivingKey;
use crate::{AlgorithmId, KeyHandle, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
/// Where a part's provider draws the randomness of a new key: it fills the whole buffer or fails.
pub use leaf_crypto::Draw;
use leaf_crypto::PartSecret;
use std::collections::BTreeMap;

/// The purpose of a part key's handle.
pub const PURPOSE_PART_KEY: Purpose = Purpose::new("secret.part_key");

/// One kept part key. The private half is in its provider's own form, in the leaf's guarded storage
/// (wiped when dropped, never printed); the type has no `Debug` and no serde form.
pub(crate) struct PartKey {
    algorithm: AlgorithmId,
    public: Vec<u8>,
    private: PartSecret,
}

/// The part keys a keystore keeps, by handle.
pub(crate) type PartKeys = BTreeMap<KeyHandle, PartKey>;

/// The ONE rule of a part key's handle: the algorithm's id as the catalogue writes it, then the
/// public bytes. Equal bytes under two algorithms are two handles.
pub(crate) fn handle_of(algorithm: AlgorithmId, public: &[u8]) -> KeyHandle {
    KeyHandle(Id::of(
        PURPOSE_PART_KEY,
        &[&algorithm.0.to_be_bytes(), public],
    ))
}

/// The leaf's refusal in Secret's words. The text is the catalogue's own and names no key byte.
fn refused(e: leaf_crypto::Error) -> Refusal {
    let word = match e {
        leaf_crypto::Error::UnknownAlgorithm(_) => words::ALGORITHM_UNKNOWN,
        _ => words::PART_KEY_NOT_MADE,
    };
    Refusal::new(word, format!("{e}; no key was made and nothing was kept"))
}

impl Keystore {
    /// Makes a key of its own for ONE part and keeps its private half; gives the handle and the
    /// public bytes that go into a key record. Saved before they are given: a record may name the
    /// key at once. Refused, with nothing kept: `secret.algorithm_unknown` for an id that is no row
    /// of the catalogue (every row carries its code), `secret.part_key_not_made` when the provider
    /// gives no key. The private half cannot be read back through any entry of this crate.
    /// Every random byte of the key comes from `draw`: this entry reads no source of its own.
    pub fn make_part_key(
        &mut self,
        algorithm: AlgorithmId,
        draw: &mut Draw<'_>,
    ) -> Result<(KeyHandle, Vec<u8>), Refusal> {
        let part = leaf_crypto::algorithm(algorithm).map_err(refused)?;
        self.make_part_key_of(part, draw)
    }

    /// [`Keystore::make_part_key`] for a part handed in as a value: a row of the catalogue, or a
    /// provider of a test's own under a row's id and sizes.
    pub(crate) fn make_part_key_of(
        &mut self,
        part: &leaf_crypto::Algorithm<'_>,
        draw: &mut Draw<'_>,
    ) -> Result<(KeyHandle, Vec<u8>), Refusal> {
        // The leaf refuses a pair that is not of the row's sizes, so a key kept here is of them.
        let pair = part.generate_key(draw).map_err(refused)?;
        // A key this keystore already holds is not made again: its entry and its file stay as they are.
        if self.part_key(part.facts.id, &pair.public_key).is_some() {
            return Err(Refusal::new(
                words::PART_KEY_NOT_MADE,
                "the provider gave a key this keystore already holds; no key was made and nothing was changed",
            ));
        }
        let handle = handle_of(part.facts.id, &pair.public_key);
        let public = pair.public_key.clone();
        let unsaved_before = self.unsaved;
        self.part_keys.insert(
            handle,
            PartKey {
                algorithm: part.facts.id,
                public: pair.public_key,
                private: pair.secret_key,
            },
        );
        // A key that could not be saved is not kept: nobody was given its public half, and the
        // keystore is as saved as it was before.
        // The save draws from the draw this entry was handed, as the key did.
        self.unsaved = true;
        if let Err(refusal) = self.save_from(&mut crate::envelope::DrawRng(draw)) {
            self.part_keys.remove(&handle);
            self.unsaved = unsaved_before;
            return Err(refusal);
        }
        Ok((handle, public))
    }

    /// The handle of the private half this keystore holds for the public bytes `public` of
    /// `algorithm`: a key [`Keystore::make_part_key`] made, or generation 1 of today's two parts,
    /// which is the receiving seed (the bytes of [`ReceivingKey::parts`]). `None` when this
    /// keystore holds no such private half. It answers held or not held, and nothing of the key.
    /// An id that is no row of the catalogue, and bytes that are not of the row's length, are
    /// answered `None` before anything is hashed and before the receiving seed is expanded.
    pub fn part_key(&self, algorithm: AlgorithmId, public: &[u8]) -> Option<KeyHandle> {
        if leaf_crypto::facts_of(algorithm).ok()?.sizes.public_key != public.len() {
            return None;
        }
        let handle = handle_of(algorithm, public);
        let held = self.part_keys.contains_key(&handle)
            || self.receiving_secret().is_some_and(|key| {
                ReceivingKey::of(&key)
                    .parts()
                    .iter()
                    .any(|(id, bytes)| *id == algorithm && bytes.as_slice() == public)
            });
        held.then_some(handle)
    }
}

impl Keystore {
    /// The private half this keystore holds for the public bytes `public` of `algorithm`, in its provider's own
    /// form: a key [`Keystore::make_part_key`] made, or a part of generation 1, expanded from the receiving seed by
    /// the leaf ([`leaf_crypto::HybridSecretKey::part_secrets_from_seed`]). `None` where it holds none. Crate-private:
    /// only the open of a capsule in the list form asks it, and hands it to the leaf's open alone.
    pub(crate) fn part_secret(&self, algorithm: AlgorithmId, public: &[u8]) -> Option<PartSecret> {
        let handle = self.part_key(algorithm, public)?;
        if let Some(key) = self.part_keys.get(&handle) {
            return Some(PartSecret::from_slice(key.private.expose()));
        }
        let at = leaf_crypto::KEM_X25519_MLKEM1024_V1_PARTS
            .iter()
            .position(|id| *id == algorithm)?;
        let seed = self.receiving.as_ref()?;
        leaf_crypto::HybridSecretKey::part_secrets_from_seed(&seed.0, super::RECEIVING_KEY_LABEL)
            .ok()?
            .into_iter()
            .nth(at)
    }
}

/// The bytes the part keys take at the end of the keystore's contents: none when there is none.
pub(crate) fn encoded_len(keys: &PartKeys) -> usize {
    if keys.is_empty() {
        0
    } else {
        4 + keys
            .values()
            .map(|key| 2 + 4 + key.public.len() + 4 + key.private.expose().len())
            .sum::<usize>()
    }
}

/// Writes the part keys after everything else, and nothing when there is none: a keystore that
/// holds no part key is written byte for byte as before part keys existed.
pub(crate) fn encode(keys: &PartKeys, w: &mut Writer) {
    if keys.is_empty() {
        return;
    }
    w.count(keys.len());
    for key in keys.values() {
        let [high, low] = key.algorithm.0.to_be_bytes();
        w.u8(high);
        w.u8(low);
        w.bytes(&key.public);
        w.bytes(key.private.expose());
    }
}

/// One entry as [`encode`] wrote it, on borrowed bytes: the algorithm, the public half, the private half.
fn entry<'a>(r: &mut Reader<'a>) -> Option<(AlgorithmId, &'a [u8], &'a [u8])> {
    Some((
        AlgorithmId(u16::from_be_bytes([r.u8()?, r.u8()?])),
        r.bytes()?,
        r.bytes()?,
    ))
}

/// Reads what [`encode`] wrote: no part key when the contents end where they ended before part
/// keys existed. One form per state, and every entry is checked on the borrowed bytes BEFORE any
/// key is copied: at least one entry; each algorithm a row of the catalogue; both halves of
/// exactly the row's lengths; the handles strictly rising, as [`encode`] writes them (so no key
/// twice). A part of an algorithm this build does not have is refused with the rest: the file is
/// left as it is and opens under a build that has the algorithm.
pub(crate) fn decode(r: &mut Reader<'_>) -> Option<PartKeys> {
    let mut keys = PartKeys::new();
    if r.is_done() {
        return Some(keys);
    }
    let count = r.u32()?;
    let (mut ahead, mut last) = (r.clone(), None);
    for _ in 0..count {
        let (algorithm, public, private) = entry(&mut ahead)?;
        let sizes = leaf_crypto::facts_of(algorithm).ok()?.sizes;
        if public.len() != sizes.public_key || private.len() != sizes.secret_key {
            return None;
        }
        let handle = handle_of(algorithm, public);
        if last.is_some_and(|last| last >= handle) {
            return None;
        }
        last = Some(handle);
    }
    last?;
    // The part keys end the contents: what stands past the entries declared is refused here, before the copying pass.
    if !ahead.is_done() {
        return None;
    }
    for _ in 0..count {
        let (algorithm, public, private) = entry(r)?;
        keys.insert(
            handle_of(algorithm, public),
            PartKey {
                algorithm,
                public: public.to_vec(),
                private: PartSecret::from_slice(private),
            },
        );
    }
    Some(keys)
}
