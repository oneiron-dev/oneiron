use super::tests::key_generation;
use super::{
    ED25519_STACK_WIPE, MLDSA87_FASTPQ_STACK_WIPE, MLDSA87_STACK_WIPE, SLHDSA_STACK_WIPE,
    SigningKey,
};
use crate::MlDsa87ProviderId::{FastPq, RustCrypto};
use crate::stack_probe;

fn ladder(start: usize) -> [u8; 32] {
    core::array::from_fn(|i| (start + i) as u8)
}

#[test]
fn a_key_made_from_a_kept_seed_leaves_no_seed_below_its_caller() {
    use sha2::{Digest, Sha512};

    let kept = ladder(41);
    // The 24-byte labels align the seed on a SHA-512 word boundary.
    let label = b"test.leaf.kept.secret.24";
    let public_label = b"test.leaf.kept.public.24";
    let derive = |label: &[u8]| {
        Sha512::new()
            .chain_update(label)
            .chain_update(kept)
            .finalize()
    };
    let (derived, public) = (derive(label), derive(public_label));
    let seed = derived[..32].try_into().expect("32 bytes");
    let prf = derived[32..].try_into().expect("32 bytes");
    let public = public[..32].try_into().expect("32 bytes");
    let ml = SigningKey::mldsa87_from_kept_seed(label, &kept);
    let slh = SigningKey::slhdsa_sha2_256s_from_kept_seed(label, public_label, &kept);
    assert_eq!(
        ml.verifying_key(),
        SigningKey::mldsa87_from_seed(seed).verifying_key()
    );
    let expected = SigningKey::slhdsa_sha2_256s_from_seeds(seed, prf, public);
    assert_eq!(slh.verifying_key(), expected.verifying_key());

    let words: Vec<_> = kept
        .chunks_exact(8)
        .chain(derived[..32].chunks_exact(8))
        .map(|word| u64::from_be_bytes(word.try_into().expect("word")).to_ne_bytes())
        .collect();
    let secrets: Vec<_> = words
        .iter()
        .map(|word| ("seed word", word.as_slice()))
        .collect();
    key_generation(
        "RustCrypto",
        MLDSA87_STACK_WIPE,
        || SigningKey::mldsa87_from_kept_seed_rustcrypto_inner(label, &kept),
        || SigningKey::mldsa87_from_kept_seed_with(RustCrypto, label, &kept),
        &secrets,
    );
    key_generation(
        "FastPq",
        MLDSA87_FASTPQ_STACK_WIPE,
        || SigningKey::mldsa87_from_kept_seed_fastpq_inner(label, &kept),
        || SigningKey::mldsa87_from_kept_seed_with(FastPq, label, &kept),
        &secrets,
    );
    key_generation(
        "SLH-DSA",
        SLHDSA_STACK_WIPE,
        || SigningKey::slhdsa_sha2_256s_from_kept_seed_inner(label, public_label, &kept),
        || SigningKey::slhdsa_sha2_256s_from_kept_seed(label, public_label, &kept),
        &secrets,
    );
}

/// Ed25519's signer wipes its own expanded key, so the test asks for our wipe and not for a secret.
#[test]
fn an_ed25519_signature_is_followed_by_a_wipe_as_deep_as_its_constant() {
    let key = SigningKey::ed25519_from_seed(&ladder(7));
    let wiped = stack_probe::run(ED25519_STACK_WIPE + 64 * 1024, &mut || {
        drop(
            key.sign_message(b"message", &mut getrandom::SysRng)
                .expect("sign"),
        )
    });
    assert!(wiped.depth() >= ED25519_STACK_WIPE);
}
