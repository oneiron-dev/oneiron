//! Format 2 of the core's signature (the switch's piece 11): what a verdict says of each format, the pin a
//! post-quantum part is judged against, and the rules per use.

use super::*;
use crate::{Keystore, SIGNATURE_FORMAT};

const PURPOSE: Purpose = Purpose::new("test.secret.signing");
const MESSAGE: &[u8] = b"an act's canonical bytes";

/// The promise: format 1 still verifies and SAYS it is a legacy, classical-only mark; format 2 under each dual record
/// verifies as that record. The two are never reported alike, and a legacy mark meets only the rule of frequent
/// acts. The format-1 verifier of the fixed surface does not count a format-2 signature as checked.
#[test]
fn format_1_is_a_legacy_classical_only_mark_and_never_equals_format_2() {
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let keys = ks.signer_keys(&key).expect("kept here");
    let legacy = ks.sign(&key, PURPOSE, MESSAGE).expect("kept here");
    let receipt = ks.sign_for_use(&key, SignatureUse::Receipt, PURPOSE, MESSAGE).expect("kept here");
    let root = ks.sign_for_use(&key, SignatureUse::Root, PURPOSE, MESSAGE).expect("kept here");
    let verdicts = [&legacy, &receipt, &root].map(|signature| verify_verdict(&keys, PURPOSE, MESSAGE, signature));
    assert_eq!(verdicts, [SignatureVerdict::LegacyClassicalOnly, SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa)]);
    assert_eq!(verdicts.map(|v| v.format()), [Some(SIGNATURE_FORMAT), Some(SIGNATURE_FORMAT_DUAL), Some(SIGNATURE_FORMAT_DUAL)]);
    assert_eq!(verdicts.map(|v| v.is_legacy()), [true, false, false]);
    assert_eq!(verdicts[0].parts(), &[SignaturePart::Classical]);
    assert_eq!(verdicts[1].parts(), &[SignaturePart::Classical, SignaturePart::Lattice], "a receipt names the parts that signed it");
    let meets = |use_of| verdicts.map(|v| v.meets(rule_of(use_of)));
    assert_eq!(meets(SignatureUse::FrequentAct), [true, true, true]);
    assert_eq!(meets(SignatureUse::Receipt), [false, true, false]);
    for rare in [SignatureUse::Root, SignatureUse::PolicyAct, SignatureUse::MarkList] {
        assert_eq!(meets(rare), [false, false, true], "{rare:?}");
    }
    assert!(crate::verify(&keys.classical, PURPOSE, MESSAGE, &legacy));
    assert!(!crate::verify(&keys.classical, PURPOSE, MESSAGE, &receipt), "a format-2 signature is not checked by its classical part alone");
    assert_eq!(ks.sign_for_use(&key, SignatureUse::FrequentAct, PURPOSE, MESSAGE).map(|s| s.format()), Some(SIGNATURE_FORMAT));
}

/// The door: the post-quantum part is judged against the PINNED key alone. A signer pinned before format 2, another
/// signer's post-quantum key, another purpose or message, a format-2 frame around a classical record alone (the
/// forger of drill step 10 (iii), who holds the classical key), and a format-1 record under format 2: all refused.
#[test]
fn a_format_2_signature_is_judged_against_the_pinned_post_quantum_key_alone() {
    let mut ks = Keystore::in_memory();
    let (key, other) = (ks.generate(), ks.generate());
    let keys = ks.signer_keys(&key).expect("kept here");
    let signature = ks.sign_for_use(&key, SignatureUse::Receipt, PURPOSE, MESSAGE).expect("kept here");
    let refused = |keys: &SignerKeys, purpose, message: &[u8], signature: &Signature| verify_verdict(keys, purpose, message, signature) == SignatureVerdict::Refused;
    assert!(refused(&SignerKeys::classical_only(keys.classical), PURPOSE, MESSAGE, &signature));
    let swapped = SignerKeys { lattice: ks.signer_keys(&other).expect("kept here").lattice, ..keys.clone() };
    assert!(refused(&swapped, PURPOSE, MESSAGE, &signature));
    assert!(refused(&keys, Purpose::new("test.secret.signing.other"), MESSAGE, &signature));
    assert!(refused(&keys, PURPOSE, b"another act", &signature));

    // The forger holds the classical key alone: a seed of its own, the real signer's pins.
    let seed = [7; 32];
    let public = crate::public_of(&seed);
    let pinned = signer_keys_of(&seed, &public);
    assert_eq!(verify_verdict(&pinned, PURPOSE, MESSAGE, &sign_dual(&seed, &public, DualSuite::Ed25519SlhDsa, PURPOSE, MESSAGE, &mut getrandom::SysRng).expect("signs")), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa));
    let signer = public.id().to_stored();
    let classical = leaf_crypto::SigningKey::ed25519_from_seed(&seed);
    let classical_alone = leaf_crypto::sign(SuiteId::SIG_ED25519_V1, crate::RECORD_PURPOSE, crate::RECORD_EPOCH, &signer, &signed_bytes_dual(PURPOSE, MESSAGE), &[(&signer[..], &classical)], &mut getrandom::SysRng)
        .expect("signs");
    assert!(refused(&pinned, PURPOSE, MESSAGE, &Signature::of_format(SIGNATURE_FORMAT_DUAL, classical_alone.to_bytes())), "a classical record alone is no format 2");
    let legacy = ks.sign(&key, PURPOSE, MESSAGE).expect("kept here");
    assert!(refused(&keys, PURPOSE, MESSAGE, &Signature::of_format(SIGNATURE_FORMAT_DUAL, legacy.record().to_vec())));
    let mut changed = signature.to_stored();
    *changed.last_mut().expect("a byte") ^= 1;
    assert!(refused(&keys, PURPOSE, MESSAGE, &Signature::from_stored(&changed).expect("a format byte")));
}

/// The promise of the keystore: the post-quantum keys are made from the seed it already keeps, so a key made and
/// saved before has the same pinned keys after a reopen, and no byte of the keystore's file is added for them.
#[test]
fn the_post_quantum_keys_come_from_the_kept_seed_and_survive_a_reopen() {
    let dir = tempfile::tempdir().expect("a folder");
    let (key, keys) = {
        let mut ks = Keystore::open(dir.path()).expect("opens");
        let key = ks.try_generate().expect("saved");
        (key, ks.signer_keys(&key).expect("kept here"))
    };
    let files = || std::fs::read_dir(dir.path()).expect("reads").map(|f| std::fs::read(f.expect("an entry").path()).unwrap_or_default()).collect::<Vec<_>>();
    let before = files();
    let ks = Keystore::open(dir.path()).expect("opens again");
    assert_eq!(ks.signer_keys(&key), Some(keys.clone()));
    assert_eq!((keys.hash_based.as_ref().map(Vec::len), keys.lattice.as_ref().map(Vec::len)), (Some(64), Some(2_592)));
    let signature = ks.sign_for_use(&key, SignatureUse::Receipt, PURPOSE, MESSAGE).expect("kept here");
    assert_eq!(verify_verdict(&keys, PURPOSE, MESSAGE, &signature), SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87));
    assert_eq!(files(), before, "signing in format 2 writes nothing");
}

/// The rules per use are data, one row per use in its order, as part 12's table and the owner's ruling on receipts
/// say: the rare uses write Ed25519 + SLH-DSA, receipts Ed25519 + ML-DSA-87, frequent acts format 1.
#[test]
fn the_rules_per_use_are_one_row_each() {
    use SignatureUse::*;
    let uses = [Root, Release, Checkpoint, BackupCommitment, PolicyAct, MarkList, Receipt, FrequentAct];
    assert_eq!(SIGNATURE_RULES.map(|rule| rule.use_of), uses);
    for rule in &SIGNATURE_RULES {
        let written = rule.written.map_or(&[SignaturePart::Classical][..], DualSuite::parts);
        assert!(rule.needs.iter().all(|part| written.contains(part)), "{:?} writes what it needs", rule.use_of);
    }
    assert_eq!(rule_of(PolicyAct).written, Some(DualSuite::Ed25519SlhDsa));
    assert_eq!(rule_of(Receipt).written, Some(DualSuite::Ed25519MlDsa87));
    assert_eq!(rule_of(FrequentAct).written, None);
}

/// The door of the host's draw (outside reading of run 2, MED signing.rs:298): every random byte of a format-2 record
/// comes from the draw the host hands in, and a draw that fails signs nothing (`None`), never a panic.
#[test]
fn a_format_2_signature_draws_from_the_hosts_draw_and_a_failing_draw_signs_nothing() {
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let keys = ks.signer_keys(&key).expect("kept here");
    let mut drawn = 0usize;
    let mut draw = |bytes: &mut [u8]| {
        drawn += bytes.len();
        bytes.fill(7);
        Ok(())
    };
    let signature = ks.sign_for_use_from(&key, SignatureUse::Receipt, PURPOSE, MESSAGE, &mut draw).expect("signed");
    assert!(drawn > 0, "the hedge came from the host's draw");
    assert_eq!(verify_verdict(&keys, PURPOSE, MESSAGE, &signature), SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87));
    let mut failing = |_: &mut [u8]| Err(leaf_crypto::Error::Rng);
    assert_eq!(ks.sign_for_use_from(&key, SignatureUse::Receipt, PURPOSE, MESSAGE, &mut failing), None);
    assert!(ks.sign_for_use_from(&key, SignatureUse::FrequentAct, PURPOSE, MESSAGE, &mut failing).is_some(), "format 1 draws nothing");
}

/// Cross-provider receipt compatibility and per-Keystore provider isolation through `core-secret`:
/// two `Keystore`s configured for different ML-DSA-87 providers sign and verify independently
/// without touching process-global provider state, with byte-identical pinned `SignerKeys`.
#[test]
fn receipt_signed_by_either_mldsa87_provider_verifies_under_the_other() {
    let mut ks_first = Keystore::in_memory();
    let key_first = ks_first.generate();
    assert_eq!(ks_first.mldsa87_provider(), None);

    ks_first.set_mldsa87_provider(MlDsa87ProviderId::RustCrypto);
    assert_eq!(ks_first.mldsa87_provider(), Some(MlDsa87ProviderId::RustCrypto));
    let keys_first = ks_first.signer_keys(&key_first).expect("kept here");
    let _ = take_last_mldsa87_sign_provider();
    let sig_first = ks_first
        .sign_for_use(&key_first, SignatureUse::Receipt, PURPOSE, MESSAGE)
        .expect("sign under first provider");
    assert_eq!(
        take_last_mldsa87_sign_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );

    let mut ks_second = Keystore::in_memory();
    let key_second = ks_second.generate();
    ks_second.set_mldsa87_provider(MlDsa87ProviderId::FastPq);
    assert_eq!(ks_second.mldsa87_provider(), Some(MlDsa87ProviderId::FastPq));
    // Configuring a second keystore for FastPq must not affect ks_first.
    assert_eq!(ks_first.mldsa87_provider(), Some(MlDsa87ProviderId::RustCrypto));

    ks_first.set_mldsa87_provider(MlDsa87ProviderId::FastPq);
    let keys_second = ks_first.signer_keys(&key_first).expect("kept here");
    assert_eq!(
        keys_first, keys_second,
        "pinned SignerKeys are byte-identical across providers"
    );
    let _ = take_last_mldsa87_verify_provider();
    assert_eq!(
        verify_verdict_with_provider(
            MlDsa87ProviderId::FastPq,
            &keys_second,
            PURPOSE,
            MESSAGE,
            &sig_first
        ),
        SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87),
        "second provider verifies first provider receipt"
    );
    assert_eq!(
        take_last_mldsa87_verify_provider(),
        Some(MlDsa87ProviderId::FastPq)
    );

    let _ = take_last_mldsa87_sign_provider();
    let sig_second = ks_second
        .sign_for_use(&key_second, SignatureUse::Receipt, PURPOSE, MESSAGE)
        .expect("sign under second provider");
    assert_eq!(
        take_last_mldsa87_sign_provider(),
        Some(MlDsa87ProviderId::FastPq)
    );
    let keys_other = ks_second.signer_keys(&key_second).expect("kept here");

    let _ = take_last_mldsa87_verify_provider();
    assert_eq!(
        verify_verdict_with_provider(
            MlDsa87ProviderId::RustCrypto,
            &keys_other,
            PURPOSE,
            MESSAGE,
            &sig_second
        ),
        SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87),
        "first provider verifies second provider receipt"
    );
    assert_eq!(
        take_last_mldsa87_verify_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );
}
