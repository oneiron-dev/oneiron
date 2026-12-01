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
//! what it needs from the operating system's source (the one source of the core, as
//! [`Keystore::random`]) and gives the pair. The keystore keeps the private half in the provider's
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
use std::collections::BTreeMap;
use zeroize::Zeroizing;

/// The purpose of a part key's handle.
pub const PURPOSE_PART_KEY: Purpose = Purpose::new("secret.part_key");

/// One kept part key. The private half is in its provider's own form and is wiped when dropped;
/// the type has no `Debug` and no serde form.
pub(crate) struct PartKey {
    algorithm: AlgorithmId,
    public: Vec<u8>,
    private: Zeroizing<Vec<u8>>,
}

/// The part keys a keystore keeps, by handle.
pub(crate) type PartKeys = BTreeMap<KeyHandle, PartKey>;

/// The ONE rule of a part key's handle: the algorithm's id as the catalogue writes it, then the
/// public bytes. Equal bytes under two algorithms are two handles.
fn handle_of(algorithm: AlgorithmId, public: &[u8]) -> KeyHandle {
    KeyHandle(Id::of(PURPOSE_PART_KEY, &[&algorithm.0.to_be_bytes(), public]))
}

/// The leaf's refusal in Secret's words. The text is the catalogue's own and names no key byte.
fn refused(e: leaf_crypto::Error) -> Refusal {
    let word = match e {
        leaf_crypto::Error::UnknownAlgorithm(_) => words::ALGORITHM_UNKNOWN,
        leaf_crypto::Error::AlgorithmNotCarried(_) => words::ALGORITHM_NOT_CARRIED,
        _ => words::PART_KEY_NOT_MADE,
    };
    Refusal::new(word, format!("{e}; no key was made and nothing was kept"))
}

impl Keystore {
    /// Makes a key of its own for ONE part and keeps its private half; gives the handle and the
    /// public bytes that go into a key record. Saved before they are given: a record may name the
    /// key at once. Refused, with nothing kept: `secret.algorithm_unknown` for an id that is no row
    /// of the catalogue, `secret.algorithm_not_carried` for a row whose code this build does not
    /// carry. The private half cannot be read back through any entry of this crate.
    pub fn make_part_key(&mut self, algorithm: AlgorithmId) -> Result<(KeyHandle, Vec<u8>), Refusal> {
        let part = leaf_crypto::algorithm(algorithm).map_err(refused)?;
        self.make_part_key_of(part)
    }

    /// [`Keystore::make_part_key`] for a part handed in as a value: a row of the catalogue, or a
    /// part a test made (the catalogue is closed, so no id finds that one).
    pub(crate) fn make_part_key_of(&mut self, part: &leaf_crypto::Algorithm<'_>) -> Result<(KeyHandle, Vec<u8>), Refusal> {
        let mut source = getrandom::SysRng;
        let pair = part.generate_key(&mut leaf_crypto::draw_from(&mut source)).map_err(refused)?;
        let sizes = part.facts.sizes;
        if (pair.public_key.len(), pair.secret_key.len()) != (sizes.public_key, sizes.secret_key) {
            return Err(Refusal::new(words::PART_KEY_NOT_MADE, format!("the provider of {} gave a key that is not of the catalogue's sizes; nothing was kept", part.facts.name)));
        }
        let handle = handle_of(part.facts.id, &pair.public_key);
        let public = pair.public_key.clone();
        self.part_keys.insert(handle, PartKey { algorithm: part.facts.id, public: pair.public_key, private: pair.secret_key });
        // A key that could not be saved is not kept: nobody was given its public half.
        if let Err(refusal) = self.changed() {
            self.part_keys.remove(&handle);
            return Err(refusal);
        }
        Ok((handle, public))
    }

    /// The handle of the private half this keystore holds for the public bytes `public` of
    /// `algorithm`: a key [`Keystore::make_part_key`] made, or generation 1 of today's two parts,
    /// which is the receiving seed (the bytes of [`ReceivingKey::parts`]). `None` when this
    /// keystore holds no such private half. It answers held or not held, and nothing of the key.
    pub fn part_key(&self, algorithm: AlgorithmId, public: &[u8]) -> Option<KeyHandle> {
        let handle = handle_of(algorithm, public);
        let held = self.part_keys.contains_key(&handle)
            || self.receiving_secret().is_some_and(|key| ReceivingKey::of(&key).parts().iter().any(|(id, bytes)| *id == algorithm && bytes.as_slice() == public));
        held.then_some(handle)
    }
}

/// The bytes the part keys take at the end of the keystore's contents: none when there is none.
pub(crate) fn encoded_len(keys: &PartKeys) -> usize {
    if keys.is_empty() { 0 } else { 4 + keys.values().map(|key| 2 + 4 + key.public.len() + 4 + key.private.len()).sum::<usize>() }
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
        w.bytes(&key.private);
    }
}

/// Reads what [`encode`] wrote: no part key when the contents end where they ended before part
/// keys existed. One form per state: an empty list and a key written twice are not read. An
/// algorithm this build does not know is kept as it is and written back unchanged.
pub(crate) fn decode(r: &mut Reader<'_>) -> Option<PartKeys> {
    let mut keys = PartKeys::new();
    if r.is_done() {
        return Some(keys);
    }
    let count = r.u32()? as usize;
    for _ in 0..count {
        let algorithm = AlgorithmId(u16::from_be_bytes([r.u8()?, r.u8()?]));
        let public = r.bytes()?.to_vec();
        let private = Zeroizing::new(r.bytes()?.to_vec());
        keys.insert(handle_of(algorithm, &public), PartKey { algorithm, public, private });
    }
    (count > 0 && keys.len() == count).then_some(keys)
}
