use rand_core::{TryCryptoRng, TryRng};
use sha2::block_api::compress512;
use slh_dsa::Sha2_256s;

use super::{
    ED25519_STACK_WIPE, MLDSA87_FASTPQ_STACK_WIPE, MLDSA87_STACK_WIPE, SLHDSA_STACK_WIPE,
    SigningKey,
};
use crate::MlDsa87ProviderId::{FastPq, RustCrypto};
use crate::replay::TestRng;
use crate::stack_probe;

/// The SHA-512 initial hash value (FIPS 180-4, 5.3.5).
const SHA512_IV: [u64; 8] = [
    0x6a09_e667_f3bc_c908,
    0xbb67_ae85_84ca_a73b,
    0x3c6e_f372_fe94_f82b,
    0xa54f_f53a_5f1d_36f1,
    0x510e_527f_ade6_82d1,
    0x9b05_688c_2b3e_6c1f,
    0x1f83_d9ab_fb41_bd6b,
    0x5be0_cd19_137e_2179,
];

/// The SHA-512 state, as it sits in memory, after absorbing `key` XOR `pad` (one
/// block): what an HMAC keyed by `key` holds, and enough to compute it.
fn hmac_midstate(key: &[u8; 32], pad: u8) -> Vec<u8> {
    let mut block = [pad; 128];
    for (b, k) in block.iter_mut().zip(key) {
        *b ^= k;
    }
    let mut state = SHA512_IV;
    compress512(&mut state, &[block]);
    state.into_iter().flat_map(u64::to_ne_bytes).collect()
}

fn ladder(start: usize) -> [u8; 32] {
    core::array::from_fn(|i| (start + i * 37) as u8)
}

const MESSAGE: &[u8] = b"record transcript";

// Every request starts at the same byte so the probe knows the randomizer.
fn ladder_rng() -> impl TryCryptoRng {
    TestRng(|dst: &mut [u8]| {
        for (i, byte) in dst.iter_mut().enumerate() {
            *byte = (17 + i * 53) as u8;
        }
        Ok(())
    })
}

fn randomizer() -> [u8; 32] {
    let mut bytes = [0; 32];
    ladder_rng().try_fill_bytes(&mut bytes).expect("ladder");
    bytes
}

fn check_wipe(
    name: &str,
    wipe: usize,
    bare: &stack_probe::Below,
    wiped: &stack_probe::Below,
    secrets: &[(&str, &[u8])],
) {
    assert!(
        bare.depth() <= wipe,
        "{name} reached {} bytes, limit {wipe}",
        bare.depth()
    );
    assert!(
        wiped.depth() >= wipe,
        "{name} wiped {} bytes, need {wipe}",
        wiped.depth()
    );
    for (field, bytes) in secrets {
        assert_eq!(
            wiped.depth_of(bytes),
            None,
            "{name} left {field} on the stack"
        );
    }
}

#[test]
fn record_signing_leaves_no_signing_secret_below_its_caller() {
    let (sk_seed, sk_prf, pk_seed) = (ladder(3), ladder(101), ladder(199));
    let slh = SigningKey::SlhDsaSha2_256s(Box::new(
        slh_dsa::SigningKey::<Sha2_256s>::slh_keygen_internal(&sk_seed, &sk_prf, &pk_seed),
    ));
    let span = SLHDSA_STACK_WIPE + 64 * 1024;
    let bare = stack_probe::run(span, &mut || {
        slh.sign_message_inner(MESSAGE, &mut ladder_rng())
            .expect("sign");
    });
    let wiped = stack_probe::run(span, &mut || {
        slh.sign_message(MESSAGE, &mut ladder_rng()).expect("sign");
    });
    let secrets: &[(&str, &[u8])] = &[
        ("sk.seed", &sk_seed),
        ("sk.prf", &sk_prf),
        ("sk.prf ^ ipad", &sk_prf.map(|b| b ^ 0x36)),
        ("sk.prf ^ opad", &sk_prf.map(|b| b ^ 0x5c)),
        ("hmac(sk.prf) inner state", &hmac_midstate(&sk_prf, 0x36)),
        ("hmac(sk.prf) outer state", &hmac_midstate(&sk_prf, 0x5c)),
        ("randomizer", &randomizer()),
    ];
    check_wipe("SLH-DSA", SLHDSA_STACK_WIPE, &bare, &wiped, secrets);

    // ed25519-dalek clears its own expanded key. Measure its bare reach.
    let ed = SigningKey::Ed25519(Box::new(ed25519_dalek::SigningKey::from_bytes(&ladder(57))));
    let bare = stack_probe::run(ED25519_STACK_WIPE + 64 * 1024, &mut || {
        ed.sign_message_inner(MESSAGE, &mut ladder_rng())
            .expect("sign");
    });
    assert!(bare.depth() <= ED25519_STACK_WIPE);
}

fn shake<const N: usize>(inputs: &[&[u8]]) -> [u8; N] {
    use sha3::Shake256;
    use sha3::digest::{ExtendableOutput, Update, XofReader};

    let mut h = Shake256::default();
    for bytes in inputs {
        h.update(bytes);
    }
    let mut out = [0; N];
    h.finalize_xof().read(&mut out);
    out
}

#[test]
fn mldsa87_record_signing_leaves_no_signing_secret_below_its_caller() {
    let xi = ladder(11);
    let first = SigningKey::mldsa87_from_seed_with(RustCrypto, &xi);
    // FIPS 204 KeyGen_internal with k = 8 and l = 7, then Algorithm 7.
    let squeezed = shake::<128>(&[&xi, &[8, 7]]);
    let k = &squeezed[96..];
    let rnd = randomizer();
    let tr = shake::<64>(&[&first.verifying_key().to_bytes()]);
    let mu = shake::<64>(&[&tr, &[0, 0], MESSAGE]);
    let rhopp = shake::<64>(&[k, &rnd, &mu]);
    let secrets: &[(&str, &[u8])] = &[
        ("K", k),
        ("rnd", &rnd),
        ("rho''", &rhopp),
        ("mu", &mu),
        ("tr", &tr),
    ];
    let span = MLDSA87_STACK_WIPE + 64 * 1024;
    let bare = stack_probe::run(span, &mut || {
        first
            .sign_message_inner(MESSAGE, &mut ladder_rng())
            .expect("sign");
    });
    let wiped = stack_probe::run(span, &mut || {
        first
            .sign_message(MESSAGE, &mut ladder_rng())
            .expect("sign");
    });
    check_wipe("RustCrypto", MLDSA87_STACK_WIPE, &bare, &wiped, secrets);

    let second = SigningKey::mldsa87_from_seed_with(FastPq, &xi);
    let SigningKey::MlDsa87(ref key) = second else {
        unreachable!("ML-DSA-87 key");
    };
    let bare = stack_probe::run(span, &mut || {
        SigningKey::sign_mldsa87_fastpq_inner(key, MESSAGE, &mut ladder_rng()).expect("sign");
    });
    let wiped = stack_probe::run(span, &mut || {
        second
            .sign_message(MESSAGE, &mut ladder_rng())
            .expect("sign");
    });
    check_wipe("FastPq", MLDSA87_FASTPQ_STACK_WIPE, &bare, &wiped, secrets);
    // FastPq clears its own C/assembly workspace before the Rust guard runs.
    assert_eq!(bare.depth_of(k), None, "FastPq left K");
    assert_eq!(bare.depth_of(&rhopp), None, "FastPq left rho''");
}

pub(super) fn key_generation(
    name: &str,
    wipe: usize,
    bare: impl Fn() -> SigningKey,
    guarded: impl Fn() -> SigningKey,
    secrets: &[(&str, &[u8])],
) -> stack_probe::Below {
    let span = wipe.max(128 * 1024) + 64 * 1024;
    let bare = stack_probe::run(span, &mut || drop(bare()));
    let wiped = stack_probe::run(span, &mut || drop(guarded()));
    check_wipe(name, wipe, &bare, &wiped, secrets);
    bare
}

#[test]
fn post_quantum_key_generation_leaves_no_secret_below_its_caller() {
    let xi = ladder(23);
    let squeezed = shake::<128>(&[&xi, &[8, 7]]);
    let secrets = [("rho'", &squeezed[32..96]), ("K", &squeezed[96..])];
    key_generation(
        "RustCrypto",
        MLDSA87_STACK_WIPE,
        || SigningKey::mldsa87_from_seed_rustcrypto_inner(&xi),
        || SigningKey::mldsa87_from_seed_with(RustCrypto, &xi),
        &secrets,
    );
    let bare = key_generation(
        "FastPq",
        MLDSA87_FASTPQ_STACK_WIPE,
        || SigningKey::mldsa87_from_seed_fastpq_inner(&xi),
        || SigningKey::mldsa87_from_seed_with(FastPq, &xi),
        &secrets,
    );
    for (field, bytes) in secrets {
        assert_eq!(bare.depth_of(bytes), None, "FastPq left {field}");
    }
    let (seed, prf, public) = (ladder(5), ladder(105), ladder(205));
    key_generation(
        "SLH-DSA",
        SLHDSA_STACK_WIPE,
        || SigningKey::slhdsa_sha2_256s_from_seeds_inner(&seed, &prf, &public),
        || SigningKey::slhdsa_sha2_256s_from_seeds(&seed, &prf, &public),
        &[("sk.seed", &seed), ("sk.prf", &prf)],
    );
}
