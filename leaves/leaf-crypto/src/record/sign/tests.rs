// COPIED FROM crates/oneiron-crypto/src/record/sign/tests.rs @ fc850abbb26
//! Record signing's stack wipe (RustCrypto/meta#38): `sign_message` leaves no secret of its
//! signer below its caller, and the wipe runs as deep as its constant. Run in a release build, this
//! is also the check that `sign_message_inner` stays out of line: inlined, its frame (and
//! the randomizer in it) would be `sign_message`'s own, above the wipe.

use core::convert::Infallible;

use rand_core::{TryCryptoRng, TryRng};
use sha2::block_api::compress512;
use slh_dsa::Sha2_256s;

use super::{
    ED25519_STACK_WIPE, MLDSA87_FASTPQ_STACK_WIPE, MLDSA87_STACK_WIPE, SLHDSA_STACK_WIPE,
    SigningKey,
};
use crate::catalogue::mldsa87::MlDsa87ProviderId;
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

/// Fills every request with the same ladder, so the SLH-DSA randomizer is known.
struct LadderRng;
impl TryRng for LadderRng {
    type Error = Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        Ok(u32::from_le_bytes([17, 70, 123, 176]))
    }
    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        Ok(u64::from_le_bytes([17, 70, 123, 176, 229, 26, 79, 132]))
    }
    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Infallible> {
        for (i, byte) in dst.iter_mut().enumerate() {
            *byte = (17 + i * 53) as u8;
        }
        Ok(())
    }
}
impl TryCryptoRng for LadderRng {}

#[test]
fn record_signing_leaves_no_signing_secret_below_its_caller() {
    let (sk_seed, sk_prf, pk_seed) = (ladder(3), ladder(101), ladder(199));
    let slh = SigningKey::SlhDsaSha2_256s(Box::new(
        slh_dsa::SigningKey::<Sha2_256s>::slh_keygen_internal(&sk_seed, &sk_prf, &pk_seed),
    ));
    let mut randomizer = [0u8; 32];
    LadderRng.try_fill_bytes(&mut randomizer).expect("ladder");
    let span = SLHDSA_STACK_WIPE + 64 * 1024;

    let bare = stack_probe::run(span, &mut || {
        slh.sign_message_inner(b"record transcript", &mut LadderRng)
            .expect("sign");
    });
    let wiped = stack_probe::run(span, &mut || {
        slh.sign_message(b"record transcript", &mut LadderRng)
            .expect("sign");
    });
    let secrets = [
        ("sk.seed", sk_seed.to_vec()),
        ("sk.prf", sk_prf.to_vec()),
        ("sk.prf ^ ipad", sk_prf.map(|b| b ^ 0x36).to_vec()),
        ("sk.prf ^ opad", sk_prf.map(|b| b ^ 0x5c).to_vec()),
        ("hmac(sk.prf) inner state", hmac_midstate(&sk_prf, 0x36)),
        ("hmac(sk.prf) outer state", hmac_midstate(&sk_prf, 0x5c)),
        ("randomizer", randomizer.to_vec()),
    ];
    eprintln!(
        "slh-dsa: signing reached {} bytes below its caller; the wipe covers {}",
        bare.depth(),
        SLHDSA_STACK_WIPE
    );
    for (name, bytes) in &secrets {
        eprintln!(
            "slh-dsa: {name}: bare {:?}, wiped {:?}",
            bare.depth_of(bytes),
            wiped.depth_of(bytes)
        );
    }

    // ed25519-dalek wipes its expanded key itself, so only the reach is checked: the
    // wipe must cover what the signer touched.
    let ed = SigningKey::Ed25519(Box::new(ed25519_dalek::SigningKey::from_bytes(&ladder(57))));
    let ed_bare = stack_probe::run(ED25519_STACK_WIPE + 64 * 1024, &mut || {
        ed.sign_message_inner(b"record transcript", &mut LadderRng)
            .expect("sign");
    });
    eprintln!(
        "ed25519: signing reached {} bytes below its caller; the wipe covers {}",
        ed_bare.depth(),
        ED25519_STACK_WIPE
    );

    assert!(bare.depth() <= SLHDSA_STACK_WIPE);
    assert!(ed_bare.depth() <= ED25519_STACK_WIPE);
    // Whether the bare signer leaves a secret is the compiler's to say, and any change of the crate may turn it; that
    // the wipe ran as deep as its constant is not.
    assert!(wiped.depth() >= SLHDSA_STACK_WIPE);
    for (name, bytes) in &secrets {
        assert_eq!(wiped.depth_of(bytes), None, "{name} left on the stack");
    }
}

/// The stack promise for ML-DSA-87: `sign_message` leaves neither its hedge (`rnd`) nor the
/// key's `K` below its caller, and the wipe runs and covers all the signer reached. `K` is
/// the last 32 bytes FIPS 204 KeyGen_internal squeezes from
/// H(xi || k || l), with k = 8 and l = 7 for ML-DSA-87.
#[test]
fn mldsa87_record_signing_leaves_no_signing_secret_below_its_caller() {
    use sha3::Shake256;
    use sha3::digest::{ExtendableOutput, Update, XofReader};

    let xi = ladder(11);
    let mut squeezed = [0u8; 32 + 64 + 32];
    let mut h = Shake256::default();
    h.update(&xi);
    h.update(&[8, 7]);
    h.finalize_xof().read(&mut squeezed);
    let k = squeezed[96..].to_vec();
    let mut rnd = [0u8; 32];
    LadderRng.try_fill_bytes(&mut rnd).expect("ladder");
    let span = MLDSA87_STACK_WIPE + 64 * 1024;

    // First provider (`ml-dsa` 0.1.2): `sign_message` wipes its stack as deep as its constant
    // and leaves no secret below its caller. `rho''` is FIPS 204 Algorithm 7's 64-byte
    // private signing seed `H(K || rnd || mu)` from which the secret mask `y` is expanded.
    let first = SigningKey::mldsa87_from_seed_with(MlDsa87ProviderId::RustCrypto, &xi);
    let mut tr = [0u8; 64];
    let mut h_tr = Shake256::default();
    h_tr.update(&first.verifying_key().to_bytes());
    h_tr.finalize_xof().read(&mut tr);
    let mut mu = [0u8; 64];
    let mut h_mu = Shake256::default();
    h_mu.update(&tr);
    h_mu.update(&[0, 0]);
    h_mu.update(b"record transcript");
    h_mu.finalize_xof().read(&mut mu);
    let mut rhopp = [0u8; 64];
    let mut h_rhopp = Shake256::default();
    h_rhopp.update(&k);
    h_rhopp.update(&rnd);
    h_rhopp.update(&mu);
    h_rhopp.finalize_xof().read(&mut rhopp);
    let secrets = [
        ("K", k),
        ("rnd", rnd.to_vec()),
        ("rho''", rhopp.to_vec()),
        ("mu", mu.to_vec()),
        ("tr", tr.to_vec()),
    ];
    let bare_first = stack_probe::run(span, &mut || {
        first
            .sign_message_inner(b"record transcript", &mut LadderRng)
            .expect("sign");
    });
    let wiped_first = stack_probe::run(span, &mut || {
        first
            .sign_message(b"record transcript", &mut LadderRng)
            .expect("sign");
    });
    eprintln!(
        "ml-dsa-87 (ml-dsa): signing reached {} bytes below its caller; the wipe covers {}",
        bare_first.depth(),
        MLDSA87_STACK_WIPE
    );
    for (name, bytes) in &secrets {
        eprintln!(
            "ml-dsa-87 (ml-dsa): {name}: bare {:?}, wiped {:?}",
            bare_first.depth_of(bytes),
            wiped_first.depth_of(bytes)
        );
    }
    assert!(bare_first.depth() <= MLDSA87_STACK_WIPE);
    assert!(wiped_first.depth() >= MLDSA87_STACK_WIPE);
    for (name, bytes) in &secrets {
        assert_eq!(
            wiped_first.depth_of(bytes),
            None,
            "ml-dsa: {name} left on the stack"
        );
    }

    // Second provider (`fastpq`): clears its own C/assembly secret work areas (`K`, `rho''`),
    // while Rust's `MLDSA87_FASTPQ_STACK_WIPE` guard covers the full `fastpq` signing stack depth
    // (including `mu`, `tr`, and `rnd`). Both bounds are checked against `MLDSA87_FASTPQ_STACK_WIPE`
    // itself so removing the wipe guard or shrinking the constant fails immediately.
    let second = SigningKey::mldsa87_from_seed_with(MlDsa87ProviderId::FastPq, &xi);
    let SigningKey::MlDsa87(ref second_key) = second else {
        unreachable!("mldsa87 key");
    };
    let bare_second = stack_probe::run(span, &mut || {
        SigningKey::sign_mldsa87_fastpq_inner(second_key, b"record transcript", &mut LadderRng)
            .expect("sign");
    });
    let wiped_second = stack_probe::run(span, &mut || {
        second
            .sign_message(b"record transcript", &mut LadderRng)
            .expect("sign");
    });
    eprintln!(
        "ml-dsa-87 (fastpq): signing reached {} bytes below its caller; the wipe covers {}",
        bare_second.depth(),
        MLDSA87_FASTPQ_STACK_WIPE
    );
    for (name, bytes) in &secrets {
        eprintln!(
            "ml-dsa-87 (fastpq): {name}: bare {:?}, wiped {:?}",
            bare_second.depth_of(bytes),
            wiped_second.depth_of(bytes)
        );
    }
    assert!(
        bare_second.depth() <= MLDSA87_FASTPQ_STACK_WIPE,
        "ml-dsa-87 (fastpq): bare signing depth {} exceeded MLDSA87_FASTPQ_STACK_WIPE ({})",
        bare_second.depth(),
        MLDSA87_FASTPQ_STACK_WIPE
    );
    assert!(
        wiped_second.depth() >= MLDSA87_FASTPQ_STACK_WIPE,
        "ml-dsa-87 (fastpq): signing wipe depth {} was shallower than MLDSA87_FASTPQ_STACK_WIPE ({})",
        wiped_second.depth(),
        MLDSA87_FASTPQ_STACK_WIPE
    );
    assert_eq!(
        bare_second.depth_of(&secrets[0].1),
        None,
        "fastpq clears its own C/asm stack work area so K is not left behind"
    );
    assert_eq!(
        bare_second.depth_of(&secrets[2].1),
        None,
        "fastpq clears its own C/asm stack work area so rho'' is not left behind"
    );
    for (name, bytes) in &secrets {
        assert_eq!(
            wiped_second.depth_of(bytes),
            None,
            "fastpq: {name} left on the stack"
        );
    }
}

/// The stack promise for key generation from seeds, which the core runs at every format-2
/// signature: the public door leaves no secret made from the seed below its caller, and the
/// wipe runs and covers the generator's reach.
#[test]
fn post_quantum_key_generation_leaves_no_secret_below_its_caller() {
    use sha3::Shake256;
    use sha3::digest::{ExtendableOutput, Update, XofReader};

    let xi = ladder(23);
    let mut squeezed = [0u8; 32 + 64 + 32];
    let mut h = Shake256::default();
    h.update(&xi);
    h.update(&[8, 7]);
    h.finalize_xof().read(&mut squeezed);
    let mldsa_secrets = [
        ("rho'", squeezed[32..96].to_vec()),
        ("K", squeezed[96..].to_vec()),
    ];
    let (sk_seed, sk_prf, pk_seed) = (ladder(5), ladder(105), ladder(205));
    let slh_secrets = [("sk.seed", sk_seed.to_vec()), ("sk.prf", sk_prf.to_vec())];

    let cases: [(
        &str,
        usize,
        usize,
        bool,
        &dyn Fn(),
        &dyn Fn(),
        &[(&str, Vec<u8>)],
    ); 3] = [
        (
            "ml-dsa-87 (ml-dsa)",
            MLDSA87_STACK_WIPE,
            MLDSA87_STACK_WIPE,
            false,
            &|| drop(SigningKey::mldsa87_from_seed_rustcrypto_inner(&xi)),
            &|| {
                drop(SigningKey::mldsa87_from_seed_with(
                    MlDsa87ProviderId::RustCrypto,
                    &xi,
                ))
            },
            &mldsa_secrets,
        ),
        (
            "ml-dsa-87 (fastpq)",
            MLDSA87_FASTPQ_STACK_WIPE,
            MLDSA87_FASTPQ_STACK_WIPE,
            true,
            &|| drop(SigningKey::mldsa87_from_seed_fastpq_inner(&xi)),
            &|| {
                drop(SigningKey::mldsa87_from_seed_with(
                    MlDsa87ProviderId::FastPq,
                    &xi,
                ))
            },
            &mldsa_secrets,
        ),
        (
            "slh-dsa",
            SLHDSA_STACK_WIPE,
            SLHDSA_STACK_WIPE,
            false,
            &|| {
                drop(SigningKey::slhdsa_sha2_256s_from_seeds_inner(
                    &sk_seed, &sk_prf, &pk_seed,
                ))
            },
            &|| {
                drop(SigningKey::slhdsa_sha2_256s_from_seeds(
                    &sk_seed, &sk_prf, &pk_seed,
                ))
            },
            &slh_secrets,
        ),
    ];
    for (name, reach, wipe, self_clearing, bare_step, door, secrets) in cases {
        let span = reach.max(128 * 1024) + 64 * 1024;
        let bare = stack_probe::run(span, &mut || bare_step());
        let wiped = stack_probe::run(span, &mut || door());
        eprintln!(
            "{name}: key generation reached {} bytes below its caller; the wipe covers {wipe}",
            bare.depth()
        );
        for (secret, bytes) in secrets {
            eprintln!(
                "{name}: {secret}: bare {:?}, wiped {:?}",
                bare.depth_of(bytes),
                wiped.depth_of(bytes)
            );
            assert_eq!(
                wiped.depth_of(bytes),
                None,
                "{name}: {secret} left on the stack"
            );
            if self_clearing {
                assert_eq!(
                    bare.depth_of(bytes),
                    None,
                    "{name}: fastpq clears its own stack so {secret} should not remain"
                );
            }
        }
        assert!(bare.depth() <= reach, "{name}");
        assert!(
            wiped.depth() >= wipe,
            "{name}: the wipe runs as deep as its constant"
        );
    }
}
