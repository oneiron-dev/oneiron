//! Check that the out-of-line HKDF schedule and passphrase stretch fit
//! within the stack wiped below their callers (RustCrypto/meta#38).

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
    let secrets: &[(&str, &[u8])] = &[
        ("wrap secret", &secret),
        ("prk", &prk),
        ("prk ^ ipad", &prk.map(|b| b ^ 0x36)),
        ("prk ^ opad", &prk.map(|b| b ^ 0x5c)),
        ("hmac(prk) inner state", &hmac_midstate(&prk, 0x36)),
        ("hmac(prk) outer state", &hmac_midstate(&prk, 0x5c)),
        ("payload key", &key),
    ];

    assert!(bare.depth() <= AEAD_KEY_STACK_WIPE);
    assert!(wiped.depth() >= AEAD_KEY_STACK_WIPE);
    for (name, bytes) in secrets {
        assert_eq!(wiped.depth_of(bytes), None, "{name} left on the stack");
    }
}

const COST: Argon2Cost = Argon2Cost {
    m_kib: 19 * 1024,
    t: 1,
    p: 1,
};

pub(super) fn symmetric(suite: &SuiteId) -> (Kek, SealParams<'static>, OpenPolicy<'_>) {
    let kek = Kek::from_bytes_ref(&core::array::from_fn(|i| (i * 13 + 1) as u8));
    let params = SealParams {
        suite: *suite,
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
        aead_suites: std::slice::from_ref(suite),
        kem_suites: &[],
        min_epoch: 0,
        argon2_max: COST,
    };
    (kek, params, policy)
}

#[test]
fn the_stretch_and_the_opening_key_leave_no_secret_below_their_caller() {
    let passphrase = Passphrase::new(b"a made-up passphrase of a test 0123456789").expect("p");
    let (salt, span) = ([7u8; 32], ARGON2ID_STACK_WIPE + 64 * 1024);
    let mut out = Box::new(Zeroizing::new([0u8; 32]));
    let bare = stack_probe::run(span, &mut || {
        argon2id_inner(&passphrase, &COST, &salt, &mut out).expect("argon2id");
    });
    let stretched = stack_probe::run(span, &mut || {
        argon2id(&passphrase, &COST, &salt, &mut out).expect("argon2id");
    });
    assert!(bare.depth() <= ARGON2ID_STACK_WIPE);
    assert_eq!(stretched.depth_of(&**out), None, "the stretch's output");
    let start = &passphrase.expose()[..16];
    assert_eq!(stretched.depth_of(start), None, "the passphrase");

    let (kek, params, policy) = symmetric(&SuiteId::XCHACHA20POLY1305_V1);
    let key = SealKey::SymmetricKek(&kek);
    let envelope = seal(&params, key, b"payload", &mut getrandom::SysRng).expect("seal");
    let mut payload_key = [0u8; 32];
    let (salt, header) = (envelope.header.kdf.salt(), &envelope.header_bytes);
    aead_key(kek.expose(), salt, header, &mut payload_key).expect("key");
    let mut derived = None;
    let after = stack_probe::run(AEAD_KEY_STACK_WIPE + 64 * 1024, &mut || {
        derived = Some(
            envelope
                .opening_key(OpenKey::SymmetricKek(&kek), &policy)
                .expect("key"),
        );
    });
    assert_eq!(**derived.expect("key").0, payload_key);
    assert_eq!(after.depth_of(&payload_key), None, "the payload key");
    assert_eq!(after.depth_of(kek.expose()), None, "the key-encryption key");
}
