// COPIED FROM crates/oneiron-crypto/src/record/sign/tests.rs @ fc850abbb26
//! Record signing's stack wipe (RustCrypto/meta#38): the bare SLH-DSA signer leaves its
//! secrets below its caller, and `sign_message` leaves none. Run in a release build, this
//! is also the check that `sign_message_inner` stays out of line: inlined, its frame (and
//! the randomizer in it) would be `sign_message`'s own, above the wipe.


use sha2::block_api::compress512;

use super::{MLDSA87_STACK_WIPE, SLHDSA_STACK_WIPE, SigningKey};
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

/// The stack promise for key generation from seeds, which the core runs at every format-2
/// signature: the bare generator of each post-quantum key leaves a secret made from its
/// seed below its caller, the public door leaves none, and the wipe covers its reach.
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
    let mldsa_secrets = [("rho'", squeezed[32..96].to_vec()), ("K", squeezed[96..].to_vec())];
    let (sk_seed, sk_prf, pk_seed) = (ladder(5), ladder(105), ladder(205));
    let slh_secrets = [("sk.seed", sk_seed.to_vec()), ("sk.prf", sk_prf.to_vec())];

    let cases: [(&str, usize, &dyn Fn(), &dyn Fn(), &[(&str, Vec<u8>)]); 2] = [
        ("ml-dsa-87", MLDSA87_STACK_WIPE, &|| drop(SigningKey::mldsa87_from_seed_inner(&xi)), &|| drop(SigningKey::mldsa87_from_seed(&xi)), &mldsa_secrets),
        (
            "slh-dsa",
            SLHDSA_STACK_WIPE,
            &|| drop(SigningKey::slhdsa_sha2_256s_from_seeds_inner(&sk_seed, &sk_prf, &pk_seed)),
            &|| drop(SigningKey::slhdsa_sha2_256s_from_seeds(&sk_seed, &sk_prf, &pk_seed)),
            &slh_secrets,
        ),
    ];
    for (name, wipe, bare_step, door, secrets) in cases {
        let span = wipe + 64 * 1024;
        let bare = stack_probe::run(span, &mut || bare_step());
        let wiped = stack_probe::run(span, &mut || door());
        eprintln!("{name}: key generation reached {} bytes below its caller; the wipe covers {wipe}", bare.depth());
        for (secret, bytes) in secrets {
            eprintln!("{name}: {secret}: bare {:?}, wiped {:?}", bare.depth_of(bytes), wiped.depth_of(bytes));
            assert_eq!(wiped.depth_of(bytes), None, "{name}: {secret} left on the stack");
        }
        assert!(bare.depth() <= wipe, "{name}");
        assert!(secrets.iter().any(|(_, bytes)| bare.depth_of(bytes).is_some()), "{name}: the probe must see what the bare generator leaves");
    }
}
