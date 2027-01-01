use super::{PAIR_STACK_WIPE, decapsulate, decapsulate_inner, encapsulate};
use crate::catalogue::{ml_kem_decapsulate, x25519_exchange};
use crate::keys::{HybridSecretKey, MLKEM1024_CIPHERTEXT_LEN};
use zeroize::Zeroizing;

// The bare combine writes directly into wiped heap storage. Probe it
// separately so the outer seal and open wipes cannot hide copies.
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
    assert_ne!(**wrap, [0; 32], "combine wrote no wrap secret");
    for (name, secret) in [("ML-KEM", ss_m), ("X25519", ss_x), ("wrap", **wrap)] {
        assert_eq!(combined.depth_of(&secret), None, "combine left {name}");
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
    assert_eq!(
        **wrap, sealed_secret,
        "the open gives the seal's wrap secret"
    );

    let ss_m = ml_kem_decapsulate(key.mlkem(), ct_m).expect("ml-kem");
    let ss_x = x25519_exchange(key.x25519(), &x25519_dalek::PublicKey::from(*ct_x)).expect("x");
    let secrets = [
        ("ML-KEM", *ss_m),
        ("X25519", *ss_x.as_bytes()),
        ("wrap", **wrap),
    ];
    assert!(bare.depth() <= PAIR_STACK_WIPE);
    for (step, after) in [("seal", &sealed), ("open", &opened)] {
        assert!(after.depth() >= PAIR_STACK_WIPE, "{step}");
        for (name, secret) in &secrets {
            assert_eq!(after.depth_of(secret), None, "{step} left {name}");
        }
    }
}

// The second draw unwinds after ML-KEM has already drawn its message.
#[cfg(all(
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
#[test]
fn a_draw_that_panics_in_the_pairs_second_step_leaves_no_draw_on_the_stack() {
    use crate::stack_probe;
    use crate::stack_wipe::fixture::{first_draw, panic_on_second_draw};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let key = HybridSecretKey::from_seeds(&[4; 64], &[5; 32]);
    let mut rng = panic_on_second_draw();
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
