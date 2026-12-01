// PORTED FROM crates/oneiron-crypto/src/envelope/hybrid/tests.rs @ fc850abbb26
//! Every combiner input reaches the output: changing any one of them alone changes
//! the wrap secret (the transcript binding the hybrid acceptance asks for).

use super::{PAIR_STACK_WIPE, decapsulate, decapsulate_inner, encapsulate};
use crate::catalogue::{ml_kem_decapsulate, x25519_exchange};
use crate::keys::{HybridPublicKey, HybridSecretKey, MLKEM1024_CIPHERTEXT_LEN};
use zeroize::Zeroizing;

/// The combine's wrap secret as a value, for the comparisons of this file.
fn combine(
    ss_m: &[u8],
    ss_x: &[u8; 32],
    ct_m: &[u8; MLKEM1024_CIPHERTEXT_LEN],
    ct_x: &[u8; 32],
    recipient: &HybridPublicKey,
) -> Zeroizing<[u8; 32]> {
    let mut wrap_secret = Zeroizing::new([0u8; 32]);
    super::combine(ss_m, ss_x, ct_m, ct_x, recipient, &mut wrap_secret);
    wrap_secret
}

#[test]
fn changing_any_single_combiner_input_changes_the_wrap_secret() {
    let recipient = HybridSecretKey::from_seeds(&[4; 64], &[5; 32]);
    let other_mlkem = HybridSecretKey::from_seeds(&[8; 64], &[5; 32]);
    let other_x25519 = HybridSecretKey::from_seeds(&[4; 64], &[6; 32]);
    assert_eq!(
        recipient.public_key().x25519().as_bytes(),
        other_mlkem.public_key().x25519().as_bytes()
    );
    assert_eq!(
        recipient.public_key().mlkem_bytes(),
        other_x25519.public_key().mlkem_bytes()
    );

    let (ss_m, ss_x, ct_m, ct_x) = (
        [1u8; 32],
        [2u8; 32],
        [3u8; MLKEM1024_CIPHERTEXT_LEN],
        [4u8; 32],
    );
    let base = combine(&ss_m, &ss_x, &ct_m, &ct_x, recipient.public_key());
    let flip = |mut bytes: Vec<u8>| {
        bytes[0] ^= 1;
        bytes
    };
    let ss_m2 = flip(ss_m.to_vec());
    let ss_x2: [u8; 32] = flip(ss_x.to_vec()).try_into().expect("32");
    let ct_m2: [u8; MLKEM1024_CIPHERTEXT_LEN] = flip(ct_m.to_vec()).try_into().expect("1568");
    let ct_x2: [u8; 32] = flip(ct_x.to_vec()).try_into().expect("32");
    let variants = [
        (
            "ss_mlkem",
            combine(&ss_m2, &ss_x, &ct_m, &ct_x, recipient.public_key()),
        ),
        (
            "ss_x25519",
            combine(&ss_m, &ss_x2, &ct_m, &ct_x, recipient.public_key()),
        ),
        (
            "ct_mlkem",
            combine(&ss_m, &ss_x, &ct_m2, &ct_x, recipient.public_key()),
        ),
        (
            "ct_x25519",
            combine(&ss_m, &ss_x, &ct_m, &ct_x2, recipient.public_key()),
        ),
        (
            "ek_mlkem",
            combine(&ss_m, &ss_x, &ct_m, &ct_x, other_mlkem.public_key()),
        ),
        (
            "pk_x25519",
            combine(&ss_m, &ss_x, &ct_m, &ct_x, other_x25519.public_key()),
        ),
    ];
    for (input, secret) in variants {
        assert_ne!(*secret, *base, "{input} does not reach the wrap secret");
    }
}

/// The promise: sealing to the pair and opening it copy no part's secret and no
/// wrap secret to the stack, in the build this test is compiled in, whatever its
/// optimization. Stack painting finds none of the three in the 64 KB below the
/// caller of the combine alone, probed bare, with no wipe after it: the hash state
/// is on the heap and the wrap secret is written by reference into the caller's
/// wiped heap storage, never returned by value. It finds none below the caller of
/// the seal and of the open either, to 64 KB past their wipe: the two steps, which
/// do leave both parts' secrets behind (asserted on the open's bare steps, so the
/// probe is shown to see them), are wiped on every path. The test asserts no depth
/// that a build's frame layout decides but the one bound the wipe needs, so it
/// holds or fails for the build it runs in: run it with the crate at each
/// `opt-level` to show each.
#[cfg(all(
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
#[test]
fn the_pairs_seal_and_open_copy_no_secret_to_the_stack() {
    use crate::stack_probe;
    let key = HybridSecretKey::from_seeds(&[4; 64], &[5; 32]);
    let recipient = key.public_key();
    let mut wrap = Box::new(Zeroizing::new([0u8; 32]));

    let ss_m: [u8; 32] = core::array::from_fn(|i| (i * 7 + 3) as u8);
    let ss_x: [u8; 32] = core::array::from_fn(|i| (i * 11 + 90) as u8);
    let (ct_m, ct_x) = (Box::new([3u8; MLKEM1024_CIPHERTEXT_LEN]), [4u8; 32]);
    let combined = stack_probe::run(64 * 1024, &mut || {
        super::combine(&ss_m, &ss_x, &ct_m, &ct_x, recipient, &mut wrap);
    });
    assert_eq!(**wrap, *combine(&ss_m, &ss_x, &ct_m, &ct_x, recipient));
    let secrets = [("ML-KEM", ss_m), ("X25519", ss_x), ("wrap", **wrap)];
    let mut left = Vec::new();
    for (name, secret) in &secrets {
        if let Some(depth) = combined.depth_of(secret) {
            left.push(format!("the combine: the {name} secret, {depth} bytes down"));
        }
    }

    let span = PAIR_STACK_WIPE + 64 * 1024;
    let mut capsule = None;
    let sealed = stack_probe::run(span, &mut || {
        capsule = Some(encapsulate(recipient, &mut getrandom::SysRng, &mut wrap).expect("seal"));
    });
    let capsule = capsule.expect("sealed");
    let (ct_x, ct_m) = (&capsule.x25519_ephemeral, &*capsule.mlkem_ciphertext);
    let sealed_secret = **wrap;
    let bare = stack_probe::run(span, &mut || {
        decapsulate_inner(&key, ct_x, ct_m, &mut wrap).expect("open");
    });
    let opened = stack_probe::run(span, &mut || {
        decapsulate(&key, ct_x, ct_m, &mut wrap).expect("open");
    });
    assert_eq!(**wrap, sealed_secret, "the open gives the seal's wrap secret");

    let ss_m = ml_kem_decapsulate(key.mlkem(), ct_m).expect("ml-kem");
    let ss_x = x25519_exchange(key.x25519(), &x25519_dalek::PublicKey::from(*ct_x)).expect("x");
    let secrets = [("ML-KEM", *ss_m), ("X25519", *ss_x.as_bytes()), ("wrap", **wrap)];
    eprintln!(
        "pair: the combine alone reached {} bytes below its caller, the open's steps and combine {}; the wipe covers {PAIR_STACK_WIPE}",
        combined.depth(),
        bare.depth()
    );
    assert!(bare.depth() <= PAIR_STACK_WIPE, "deeper than the pair's wipe");
    assert!(
        secrets.iter().any(|(_, s)| bare.depth_of(s).is_some()),
        "the probe must see what the bare steps leave"
    );
    for (step, after) in [("seal", &sealed), ("open", &opened)] {
        for (name, secret) in &secrets {
            eprintln!(
                "pair: the {name} secret: bare open {:?}, {step} {:?}",
                bare.depth_of(secret),
                after.depth_of(secret)
            );
            if let Some(depth) = after.depth_of(secret) {
                left.push(format!("the {step}: the {name} secret, {depth} bytes down"));
            }
        }
    }
    assert!(left.is_empty(), "left on the stack: {left:?}");
}

/// The door: a draw that panics in the pair's second step (X25519's draw) does not
/// skip the pair's stack wipe. The copy the generator left of the first draw (ML-KEM's
/// `m`) is found nowhere below the pair's caller: the wipe is on a guard the unwind runs.
#[cfg(all(
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
#[test]
fn a_draw_that_panics_in_the_pairs_second_step_leaves_no_draw_on_the_stack() {
    use crate::stack_probe;
    use crate::stack_wipe::fixture::{PanicsInItsSecondDraw, first_draw};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let key = HybridSecretKey::from_seeds(&[4; 64], &[5; 32]);
    let mut rng = PanicsInItsSecondDraw::default();
    let mut wrap = Box::new(Zeroizing::new([0u8; 32]));
    let after = stack_probe::run(PAIR_STACK_WIPE + 64 * 1024, &mut || {
        let sealing = || encapsulate(key.public_key(), &mut rng, &mut wrap).map(drop);
        assert!(
            catch_unwind(AssertUnwindSafe(sealing)).is_err(),
            "the draw unwinds"
        );
    });
    let left = after.depth_of(&first_draw());
    assert!(left.is_none(), "the first draw is left {left:?} bytes down");
}
