// PORTED FROM crates/oneiron-crypto/src/envelope/seal/tests.rs @ fc850abbb26
//! The HKDF key schedule's stack wipe (RustCrypto/meta#38): the bare schedule leaves
//! its secrets below its caller, and `aead_key` leaves none. Run in a release build, this
//! is also the check that `aead_key_inner` stays out of line.

use sha2::block_api::compress256;


/// The SHA-256 initial hash value (FIPS 180-4, 5.3.3).
const SHA256_IV: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

/// The SHA-256 state, as it sits in memory, after absorbing `key` XOR `pad` (one
/// block): what an HMAC keyed by `key` holds, and enough to compute it.
fn hmac_midstate(key: &[u8; 32], pad: u8) -> Vec<u8> {
    let mut block = [pad; 64];
    for (b, k) in block.iter_mut().zip(key) {
        *b ^= k;
    }
    let mut state = SHA256_IV;
    compress256(&mut state, &[block]);
    state.into_iter().flat_map(u32::to_ne_bytes).collect()
}
