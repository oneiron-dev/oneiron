//! The one versioned format for sealed envelopes (step 2, seam 3 and choice 18).
//!
//! Format 1, as stored: `format (1 byte) | nonce (24 bytes) | ciphertext with its 16-byte tag`.
//! The cipher is XChaCha20-Poly1305 with a random nonce. The associated data is the stored id of
//! `(format, purpose, binding)` under [`PURPOSE_ENVELOPE_FRAME`], so an envelope opens only for the
//! purpose and the thing it was sealed for: a kept value's version, a piece of a Store file, the
//! keystore file. Neither the purpose nor the binding is stored; the opener names both, and a wrong
//! one fails the tag. A new format is added beside this one, never in its place.
//!
//! The sealing key never leaves this crate: [`seal_with`] and [`open_with`] are crate-private, so
//! only custody (the keystore, the file key) can seal or open.

use core_base::fingerprint::{Id, Purpose};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The version byte of the envelope format.
pub const ENVELOPE_FORMAT: u8 = 1;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
const HEAD_LEN: usize = 1 + NONCE_LEN;

/// The purpose under which an envelope's associated data is framed.
pub const PURPOSE_ENVELOPE_FRAME: Purpose = Purpose::new("secret.envelope_frame");

/// A sealed envelope. It holds only ciphertext, so it may be stored in a row, shown by length, and
/// sent; nothing outside this crate can open it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    bytes: Vec<u8>,
}

impl Envelope {
    /// Reads an envelope from stored bytes. `None` when the bytes are too short to be one, or of
    /// an unknown format.
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Envelope> {
        (bytes.len() >= HEAD_LEN + TAG_LEN && bytes[0] == ENVELOPE_FORMAT).then_some(Envelope { bytes })
    }
    pub fn format(&self) -> u8 {
        self.bytes.first().copied().unwrap_or(0)
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

impl fmt::Debug for Envelope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Envelope(format {}, {} bytes)", self.format(), self.bytes.len())
    }
}

fn associated_data(purpose: Purpose, binding: &[u8]) -> [u8; 33] {
    Id::of(PURPOSE_ENVELOPE_FRAME, &[&[ENVELOPE_FORMAT], purpose.as_str().as_bytes(), binding]).to_stored()
}

/// Seals `plain` under `key` for `purpose` and `binding`.
pub(crate) fn seal_with(key: &[u8; 32], purpose: Purpose, binding: &[u8], plain: &[u8]) -> Envelope {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    let cipher = chacha20poly1305::XChaCha20Poly1305::new(key.into());
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut nonce).expect("the operating system gives random bytes");
    let aad = associated_data(purpose, binding);
    let sealed = cipher
        .encrypt((&nonce).into(), Payload { msg: plain, aad: &aad })
        .expect("sealing in memory does not fail");
    let mut bytes = Vec::with_capacity(HEAD_LEN + sealed.len());
    bytes.push(ENVELOPE_FORMAT);
    bytes.extend_from_slice(&nonce);
    bytes.extend_from_slice(&sealed);
    Envelope { bytes }
}

/// Opens envelope bytes sealed under `key` for `purpose` and `binding`. `None` when the bytes were
/// changed, were sealed for another purpose, thing or key, or are of an unknown format.
pub(crate) fn open_with(key: &[u8; 32], purpose: Purpose, binding: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    if sealed.len() < HEAD_LEN + TAG_LEN || sealed[0] != ENVELOPE_FORMAT {
        return None;
    }
    let cipher = chacha20poly1305::XChaCha20Poly1305::new(key.into());
    let nonce: [u8; NONCE_LEN] = sealed[1..HEAD_LEN].try_into().ok()?;
    let aad = associated_data(purpose, binding);
    cipher.decrypt((&nonce).into(), Payload { msg: &sealed[HEAD_LEN..], aad: &aad }).ok()
}

/// 32 fresh random bytes: a new key, or the seed of a new id. Secret is the one notion that draws
/// randomness (ARCHITECTURE, rule 3: "only Secret makes keys"); the public draw is `Keystore::random`.
pub(crate) fn fresh_bytes32() -> [u8; 32] {
    let mut bytes = [0u8; 32];
    fill_random(&mut bytes);
    bytes
}

/// Fills `bytes` from the operating system's source of randomness, in place.
pub(crate) fn fill_random(bytes: &mut [u8]) {
    getrandom::getrandom(bytes).expect("the operating system gives random bytes");
}

/// Overwrites bytes that held a secret, with writes the compiler may not drop (`zeroize`).
/// TRIAL[secret-2]: the wipe reaches every buffer this crate names; copies the compiler, the allocator and the operating system make stay a best effort (NOTES.md, second pass).
pub(crate) fn wipe(bytes: &mut [u8]) {
    zeroize::Zeroize::zeroize(bytes);
}

/// Wipes a buffer that held a secret, its spare capacity too, and leaves it empty.
pub(crate) fn wipe_vec(bytes: &mut Vec<u8>) {
    zeroize::Zeroize::zeroize(bytes);
}

/// 32 secret bytes, wiped when dropped. Never printed, never serialized.
pub(crate) struct Secret32(pub(crate) [u8; 32]);

impl Secret32 {
    /// Drawn in place, so no copy of the bytes is left on the way.
    pub(crate) fn fresh() -> Secret32 {
        let mut s = Secret32([0u8; 32]);
        fill_random(&mut s.0);
        s
    }
    /// A second holder of the same 32 bytes (each wipes its own on drop).
    pub(crate) fn copy(&self) -> Secret32 {
        Secret32(self.0)
    }
}

impl Drop for Secret32 {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Purpose = Purpose::new("test.envelope.a");
    const B: Purpose = Purpose::new("test.envelope.b");

    #[test]
    fn an_envelope_opens_only_with_its_key_purpose_and_binding() {
        let key = fresh_bytes32();
        let env = seal_with(&key, A, b"thing-1", b"value");
        assert_eq!(env.format(), ENVELOPE_FORMAT);
        assert_eq!(open_with(&key, A, b"thing-1", env.as_bytes()).as_deref(), Some(&b"value"[..]));
        assert!(open_with(&key, B, b"thing-1", env.as_bytes()).is_none(), "another purpose");
        assert!(open_with(&key, A, b"thing-2", env.as_bytes()).is_none(), "another thing");
        assert!(open_with(&fresh_bytes32(), A, b"thing-1", env.as_bytes()).is_none(), "another key");
        let mut other_format = env.as_bytes().to_vec();
        other_format[0] = 2;
        assert!(open_with(&key, A, b"thing-1", &other_format).is_none(), "an unknown format");
        assert!(Envelope::from_bytes(other_format).is_none());
        assert!(Envelope::from_bytes(vec![1; 10]).is_none(), "too short");
        assert!(!format!("{env:?}").contains("value"));
    }
}
