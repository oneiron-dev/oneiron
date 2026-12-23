// PORTED FROM crates/oneiron-crypto/src/envelope/seal/tests.rs @ fc850abbb26
//! The HKDF key schedule's stack wipe (RustCrypto/meta#38): the bare schedule leaves
//! its secrets below its caller, and `aead_key` leaves none. Run in a release build, this
//! is also the check that `aead_key_inner` stays out of line.

use hkdf::Hkdf;
use sha2::Sha256;
use sha2::block_api::compress256;
use zeroize::Zeroizing;

use super::{
    AEAD_KEY_STACK_WIPE, ARGON2ID_STACK_WIPE, KEY_LABEL, OpenKey, OpenPolicy, SealKey, SealParams,
    aead_key, aead_key_inner, argon2id, argon2id_inner, seal,
};
use crate::envelope::{Purpose, WrapType};
use crate::keys::{Argon2Cost, Kek, Passphrase};
use crate::stack_probe;
use crate::suite::SuiteId;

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

#[test]
fn the_hkdf_key_schedule_leaves_no_secret_below_its_caller() {
    let secret: [u8; 32] = core::array::from_fn(|i| (i * 29 + 11) as u8);
    let salt = [0x42; 32];
    let header: &[u8] = b"canonical header bytes";
    let span = AEAD_KEY_STACK_WIPE + 64 * 1024;

    let bare = stack_probe::run(span, &mut || {
        let mut key = Zeroizing::new([0u8; 32]);
        aead_key_inner(&secret, &salt, header, &mut key).expect("hkdf");
    });
    let wiped = stack_probe::run(span, &mut || {
        let mut key = Zeroizing::new([0u8; 32]);
        aead_key(&secret, &salt, header, &mut key).expect("hkdf");
    });

    let (prk, hkdf) = Hkdf::<Sha256>::extract(Some(&salt), &secret);
    let prk: [u8; 32] = prk.as_slice().try_into().expect("32-byte prk");
    let mut key = [0u8; 32];
    hkdf.expand_multi_info(&[KEY_LABEL, header], &mut key)
        .expect("hkdf");
    let secrets = [
        ("wrap secret", secret.to_vec()),
        ("prk", prk.to_vec()),
        ("prk ^ ipad", prk.map(|b| b ^ 0x36).to_vec()),
        ("prk ^ opad", prk.map(|b| b ^ 0x5c).to_vec()),
        ("hmac(prk) inner state", hmac_midstate(&prk, 0x36)),
        ("hmac(prk) outer state", hmac_midstate(&prk, 0x5c)),
        ("payload key", key.to_vec()),
    ];

    eprintln!(
        "hkdf: the key schedule reached {} bytes below its caller; the wipe covers {}",
        bare.depth(),
        AEAD_KEY_STACK_WIPE
    );
    for (name, bytes) in &secrets {
        eprintln!(
            "hkdf: {name}: bare {:?}, wiped {:?}",
            bare.depth_of(bytes),
            wiped.depth_of(bytes)
        );
    }
    assert!(bare.depth() <= AEAD_KEY_STACK_WIPE);
    assert!(
        secrets
            .iter()
            .any(|(_, bytes)| bare.depth_of(bytes).is_some()),
        "the probe must see what the bare key schedule leaves"
    );
    for (name, bytes) in &secrets {
        assert_eq!(wiped.depth_of(bytes), None, "{name} left on the stack");
    }
}

/// The promise: the passphrase stretch leaves no copy of its output below its
/// caller, and an open's key derivation (`opening_key`) none of the payload key, in
/// the build this test is compiled in. Both write by reference into wiped heap
/// storage, and the stretch wipes the stack it ran on, which covers the bare
/// stretch's reach. What the payload cipher itself leaves of the key after a whole
/// seal or open is not asserted here: the crate's notes, C-29.
#[test]
fn the_stretch_and_the_opening_key_leave_no_secret_below_their_caller() {
    let passphrase = Passphrase::new(b"a made-up passphrase of a test 0123456789").expect("p");
    let cost = Argon2Cost {
        m_kib: 19 * 1024,
        t: 1,
        p: 1,
    };
    let (salt, span) = ([7u8; 32], ARGON2ID_STACK_WIPE + 64 * 1024);
    let mut out = Box::new(Zeroizing::new([0u8; 32]));
    let bare = stack_probe::run(span, &mut || {
        argon2id_inner(&passphrase, &cost, &salt, &mut out).expect("argon2id");
    });
    let stretched = stack_probe::run(span, &mut || {
        argon2id(&passphrase, &cost, &salt, &mut out).expect("argon2id");
    });
    eprintln!(
        "stretch: reached {} bytes below its caller, the wipe covers {ARGON2ID_STACK_WIPE}; its output: bare {:?}, wiped {:?}",
        bare.depth(),
        bare.depth_of(&**out),
        stretched.depth_of(&**out)
    );
    assert!(bare.depth() <= ARGON2ID_STACK_WIPE);
    assert_eq!(stretched.depth_of(&**out), None, "the stretch's output");
    let start = &passphrase.expose()[..16];
    assert_eq!(stretched.depth_of(start), None, "the passphrase");

    let kek = Kek::from_bytes_ref(&core::array::from_fn(|i| (i * 13 + 1) as u8));
    let suite = SuiteId::XCHACHA20POLY1305_V1;
    let params = SealParams {
        suite,
        purpose: Purpose::EscrowRecipient,
        epoch: 2,
        key_id: b"key-1",
        recipient: b"escrow-e",
        vault_id: b"vault-1",
    };
    let policy = OpenPolicy {
        purpose: params.purpose,
        vault_id: params.vault_id,
        recipient: params.recipient,
        key_id: params.key_id,
        wraps: &[WrapType::SymmetricKek],
        aead_suites: &[suite],
        kem_suites: &[],
        min_epoch: 0,
        argon2_max: cost,
    };
    let key = SealKey::SymmetricKek(&kek);
    let envelope = seal(&params, key, b"payload", &mut getrandom::SysRng).expect("seal");
    let mut payload_key = [0u8; 32];
    let (salt, header) = (envelope.header.kdf.salt(), &envelope.header_bytes);
    aead_key(kek.expose(), salt, header, &mut payload_key).expect("key");
    let mut derived = None;
    let after = stack_probe::run(AEAD_KEY_STACK_WIPE + 64 * 1024, &mut || {
        derived = envelope
            .opening_key(OpenKey::SymmetricKek(&kek), &policy)
            .ok();
    });
    assert_eq!(**derived.expect("key").0, payload_key);
    assert_eq!(after.depth_of(&payload_key), None, "the payload key");
    assert_eq!(after.depth_of(kek.expose()), None, "the key-encryption key");
}
