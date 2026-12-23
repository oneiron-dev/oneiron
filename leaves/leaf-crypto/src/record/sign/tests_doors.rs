//! A door of the leaf's signers that the outside reading of run 2 named: a key remade from a kept seed leaves nothing
//! of its seeds below its caller.

use super::{
    ED25519_STACK_WIPE, MLDSA87_FASTPQ_STACK_WIPE, MLDSA87_STACK_WIPE, SLHDSA_STACK_WIPE,
    SigningKey,
};
use crate::catalogue::mldsa87::MlDsa87ProviderId;
use crate::stack_probe;

/// 32 bytes counting up from `start`, as the other stack tests make their seeds.
fn ladder(start: usize) -> [u8; 32] {
    core::array::from_fn(|i| (start + i) as u8)
}

/// The stack promise for a key remade from a kept seed (outside reading of run 2, MED signing.rs:268): the SHA-512
/// that derives each part's seed from the kept seed runs inside the frames the key generation's wipe covers, so no
/// word of the kept seed or of a derived seed, as SHA-512 holds them (64-bit words in the machine's order), is left
/// below the caller; the keys are those of the derived seeds. Each label is 24 bytes, so the kept seed's words align.
#[test]
fn a_key_made_from_a_kept_seed_leaves_no_seed_below_its_caller() {
    use sha2::{Digest, Sha512};
    let kept = ladder(41);
    let (label, public_label) = (b"test.leaf.kept.secret.24".as_slice(), b"test.leaf.kept.public.24".as_slice());
    let derived = <[u8; 64]>::from(Sha512::new().chain_update(label).chain_update(kept).finalize());
    let public = <[u8; 64]>::from(Sha512::new().chain_update(public_label).chain_update(kept).finalize());
    let half = |bytes: &[u8]| -> [u8; 32] { bytes.try_into().expect("32 bytes") };
    assert_eq!(SigningKey::mldsa87_from_kept_seed(label, &kept).verifying_key(), SigningKey::mldsa87_from_seed(&half(&derived[..32])).verifying_key());
    let slh = SigningKey::slhdsa_sha2_256s_from_seeds(&half(&derived[..32]), &half(&derived[32..]), &half(&public[..32]));
    assert_eq!(SigningKey::slhdsa_sha2_256s_from_kept_seed(label, public_label, &kept).verifying_key(), slh.verifying_key());
    let word = |bytes: &[u8]| -> Vec<u8> { u64::from_be_bytes(bytes.try_into().expect("8 bytes")).to_ne_bytes().to_vec() };
    let secrets: Vec<(String, Vec<u8>)> = (0..4)
        .map(|i| (format!("kept seed word {i}"), word(&kept[8 * i..8 * i + 8])))
        .chain((0..4).map(|i| (format!("derived seed word {i}"), word(&derived[8 * i..8 * i + 8]))))
        .collect();
    let cases: [(&str, usize, &dyn Fn(), &dyn Fn()); 3] = [
        ("ml-dsa-87 (ml-dsa)", MLDSA87_STACK_WIPE, &|| drop(SigningKey::mldsa87_from_kept_seed_rustcrypto_inner(label, &kept)), &|| drop(SigningKey::mldsa87_from_kept_seed_with(MlDsa87ProviderId::RustCrypto, label, &kept))),
        ("ml-dsa-87 (fastpq)", MLDSA87_FASTPQ_STACK_WIPE, &|| drop(SigningKey::mldsa87_from_kept_seed_fastpq_inner(label, &kept)), &|| drop(SigningKey::mldsa87_from_kept_seed_with(MlDsa87ProviderId::FastPq, label, &kept))),
        ("slh-dsa", SLHDSA_STACK_WIPE, &|| drop(SigningKey::slhdsa_sha2_256s_from_kept_seed_inner(label, public_label, &kept)), &|| drop(SigningKey::slhdsa_sha2_256s_from_kept_seed(label, public_label, &kept))),
    ];
    for (name, wipe, bare_step, door) in cases {
        let span = wipe.max(128 * 1024) + 64 * 1024;
        // The bare derivation is shown beside the door; on the builders' host the probe found none of these words
        // below it either (sha2 wipes its own buffer), so the assertion is on the door alone.
        let bare = stack_probe::run(span, &mut || bare_step());
        let wiped = stack_probe::run(span, &mut || door());
        eprintln!(
            "{name}: kept-seed keygen reached {} bytes; wipe covers {wipe}",
            bare.depth()
        );
        assert!(
            bare.depth() <= wipe,
            "{name}: bare kept-seed keygen depth {} exceeded wipe constant {wipe}",
            bare.depth()
        );
        assert!(wiped.depth() >= wipe, "{name}: the wipe runs as deep as its constant");
        for (secret, bytes) in &secrets {
            eprintln!("{name}: {secret}: bare {:?}, wiped {:?}", bare.depth_of(bytes), wiped.depth_of(bytes));
            assert_eq!(wiped.depth_of(bytes), None, "{name}: the {secret} left on the stack");
        }
    }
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
