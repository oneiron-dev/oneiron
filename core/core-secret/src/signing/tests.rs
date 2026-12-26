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
    let uses = [
        Root,
        Release,
        Checkpoint,
        BackupCommitment,
        PolicyAct,
        MarkList,
        Receipt,
        ReceiptBatch,
        FrequentAct,
    ];
    assert_eq!(SIGNATURE_RULES.map(|rule| rule.use_of), uses);
    for rule in &SIGNATURE_RULES {
        let written = rule.written.map_or(&[SignaturePart::Classical][..], DualSuite::parts);
        assert!(rule.needs.iter().all(|part| written.contains(part)), "{:?} writes what it needs", rule.use_of);
    }
    assert_eq!(rule_of(PolicyAct).written, Some(DualSuite::Ed25519SlhDsa));
    assert_eq!(rule_of(Receipt).written, Some(DualSuite::Ed25519MlDsa87));
    assert_eq!(rule_of(ReceiptBatch).written, Some(DualSuite::Ed25519SlhDsa));
    assert_eq!(rule_of(ReceiptBatch).needs, &[SignaturePart::Classical, SignaturePart::HashBased]);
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

fn deterministic_draw(seed: u8) -> impl FnMut(&mut [u8]) -> Result<(), leaf_crypto::Error> {
    let mut counter = 0u64;
    move |out: &mut [u8]| {
        for chunk in out.chunks_mut(32) {
            let block = Id::of(
                Purpose::new("test.secret.signing.deterministic_rng"),
                &[&[seed], &counter.to_le_bytes()],
            );
            counter += 1;
            chunk.copy_from_slice(&block.as_bytes()[..chunk.len()]);
        }
        Ok(())
    }
}

fn sign_cached_det(
    ks: &Keystore,
    key: &crate::KeyHandle,
    use_of: SignatureUse,
    rng_seed: u8,
) -> Signature {
    let mut draw = deterministic_draw(rng_seed);
    ks.sign_for_use_from(key, use_of, PURPOSE, MESSAGE, &mut draw)
        .expect("cached dual sign succeeds")
}

fn sign_uncached_det(
    seed: &[u8; 32],
    public: &PublicKey,
    dual: DualSuite,
    provider: Option<MlDsa87ProviderId>,
    rng_seed: u8,
) -> Signature {
    let mut draw = deterministic_draw(rng_seed);
    let mut rng = crate::envelope::DrawRng(&mut draw);
    sign_dual_with(seed, public, dual, PURPOSE, MESSAGE, provider, &mut rng)
        .expect("uncached direct dual sign succeeds")
}

fn assert_cached_matches_uncached(
    ks: &Keystore,
    key: &crate::KeyHandle,
    seed: &[u8; 32],
    pinned: &SignerKeys,
    use_of: SignatureUse,
    dual: DualSuite,
    provider: Option<MlDsa87ProviderId>,
    rng_seed: u8,
    expected_derivations_after: usize,
) -> Signature {
    let _ = take_last_mldsa87_sign_provider();
    let sig_cold = sign_cached_det(ks, key, use_of, rng_seed);
    if dual == DualSuite::Ed25519MlDsa87 {
        assert_eq!(take_last_mldsa87_sign_provider(), provider);
    }
    assert_eq!(ks.test_pq_derivations(key), Some(expected_derivations_after));

    let _ = take_last_mldsa87_sign_provider();
    let sig_warm = sign_cached_det(ks, key, use_of, rng_seed);
    if dual == DualSuite::Ed25519MlDsa87 {
        assert_eq!(take_last_mldsa87_sign_provider(), provider);
    }
    assert_eq!(
        ks.test_pq_derivations(key),
        Some(expected_derivations_after),
        "second cached sign must hit the cache without re-deriving"
    );

    let sig_uncached = sign_uncached_det(seed, &pinned.classical, dual, provider, rng_seed);
    assert_eq!(
        sig_cold.to_stored(),
        sig_uncached.to_stored(),
        "cold cached signature must be byte-identical to fresh direct derivation"
    );
    assert_eq!(
        sig_warm.to_stored(),
        sig_uncached.to_stored(),
        "warm cached signature must be byte-identical to fresh direct derivation"
    );
    let verdict = match provider {
        Some(p) if dual == DualSuite::Ed25519MlDsa87 => {
            verify_verdict_with_provider(p, pinned, PURPOSE, MESSAGE, &sig_warm)
        }
        _ => verify_verdict(pinned, PURPOSE, MESSAGE, &sig_warm),
    };
    assert_eq!(verdict, SignatureVerdict::Dual(dual));
    sig_warm
}

/// Golden-vector parity, cache-hit reuse, `(dual, provider)` isolation, hedge randomness
/// preservation, and drop/zeroization on key unload and keystore close (A2-5).
#[test]
fn cached_dual_sign_matches_uncached_golden_signature_and_respects_provider() {
    fn assert_zeroize_send_sync<T: ZeroizeOnDrop + Send + Sync>() {}
    assert_zeroize_send_sync::<ExpandedSigningCache>();
    assert_zeroize_send_sync::<CachedPqKey>();

    let seed = [0x42u8; 32];
    let mut ks = Keystore::in_memory();
    let live = ks.test_live_cached_pq_keys();
    assert_eq!(live.load(Ordering::SeqCst), 0);

    let key = ks.test_insert_seed(seed);
    let public = ks.public(&key).expect("kept here");
    let pinned = signer_keys_of(&seed, &public);
    assert_eq!(ks.test_pq_derivations(&key), Some(0));
    assert_eq!(live.load(Ordering::SeqCst), 0);

    // 1. ML-DSA-87 under FastPq: cold miss + warm hit both byte-identical to uncached derivation.
    ks.set_mldsa87_provider(MlDsa87ProviderId::FastPq);
    let sig_fastpq = assert_cached_matches_uncached(
        &ks,
        &key,
        &seed,
        &pinned,
        SignatureUse::Receipt,
        DualSuite::Ed25519MlDsa87,
        Some(MlDsa87ProviderId::FastPq),
        11,
        1,
    );
    assert!(ks.test_has_pq_cached(&key, PqCacheKey::MlDsa87(MlDsa87ProviderId::FastPq)));
    assert!(!ks.test_has_pq_cached(&key, PqCacheKey::MlDsa87(MlDsa87ProviderId::RustCrypto)));
    assert!(!ks.test_has_pq_cached(&key, PqCacheKey::SlhDsa));
    assert_eq!(live.load(Ordering::SeqCst), 1);

    // Hedge randomness stays fresh per signature on the warm cache.
    let sig_other_hedge = sign_cached_det(&ks, &key, SignatureUse::Receipt, 12);
    assert_ne!(
        sig_fastpq.to_stored(),
        sig_other_hedge.to_stored(),
        "different hedge rng draws must yield different signatures even on a warm cache"
    );
    assert_eq!(
        verify_verdict_with_provider(
            MlDsa87ProviderId::FastPq,
            &pinned,
            PURPOSE,
            MESSAGE,
            &sig_other_hedge
        ),
        SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87)
    );
    assert_eq!(ks.test_pq_derivations(&key), Some(1));

    // 2. Switching provider on the same keystore must miss FastPq and use RustCrypto.
    ks.set_mldsa87_provider(MlDsa87ProviderId::RustCrypto);
    assert_cached_matches_uncached(
        &ks,
        &key,
        &seed,
        &pinned,
        SignatureUse::Receipt,
        DualSuite::Ed25519MlDsa87,
        Some(MlDsa87ProviderId::RustCrypto),
        13,
        2,
    );
    assert!(ks.test_has_pq_cached(&key, PqCacheKey::MlDsa87(MlDsa87ProviderId::RustCrypto)));
    assert_eq!(live.load(Ordering::SeqCst), 2);

    // 3. SLH-DSA dual suite on the same key occupies its own slot and matches uncached derivation.
    assert_cached_matches_uncached(
        &ks,
        &key,
        &seed,
        &pinned,
        SignatureUse::Root,
        DualSuite::Ed25519SlhDsa,
        None,
        14,
        3,
    );
    assert!(ks.test_has_pq_cached(&key, PqCacheKey::SlhDsa));
    assert_eq!(live.load(Ordering::SeqCst), 3);

    // 4. Unconfigured keystore (`mldsa87_provider() == None`) distinguishes scoped providers.
    let mut ks_scoped = Keystore::in_memory();
    let live_scoped = ks_scoped.test_live_cached_pq_keys();
    let scoped_key = ks_scoped.test_insert_seed([0x55u8; 32]);
    assert_eq!(ks_scoped.mldsa87_provider(), None);
    let _ = with_mldsa87_provider(MlDsa87ProviderId::RustCrypto, || {
        let _ = take_last_mldsa87_sign_provider();
        let sig = sign_cached_det(&ks_scoped, &scoped_key, SignatureUse::Receipt, 21);
        assert_eq!(take_last_mldsa87_sign_provider(), Some(MlDsa87ProviderId::RustCrypto));
        sig
    });
    assert_eq!(ks_scoped.test_pq_derivations(&scoped_key), Some(1));
    let _ = with_mldsa87_provider(MlDsa87ProviderId::FastPq, || {
        let _ = take_last_mldsa87_sign_provider();
        let sig = sign_cached_det(&ks_scoped, &scoped_key, SignatureUse::Receipt, 22);
        assert_eq!(take_last_mldsa87_sign_provider(), Some(MlDsa87ProviderId::FastPq));
        sig
    });
    assert_eq!(ks_scoped.test_pq_derivations(&scoped_key), Some(2));
    assert_eq!(live_scoped.load(Ordering::SeqCst), 2);
    drop(ks_scoped);
    assert_eq!(live_scoped.load(Ordering::SeqCst), 0);

    // 5. Replacing or unloading a key drops its cached expanded key immediately, and closing the
    //    keystore drops every remaining cached expanded key.
    let (kit_auth, _) = ks.hold_kit(&[0x99; 32]);
    let _ = sign_cached_det(&ks, &kit_auth, SignatureUse::Receipt, 31);
    assert_eq!(live.load(Ordering::SeqCst), 4);
    let _ = ks.hold_kit(&[0x99; 32]);
    assert_eq!(
        live.load(Ordering::SeqCst),
        3,
        "replacing a kept key slot must drop its previous cached expanded key"
    );
    let _ = sign_cached_det(&ks, &kit_auth, SignatureUse::Receipt, 32);
    assert_eq!(live.load(Ordering::SeqCst), 4);
    ks.let_kit_go();
    assert_eq!(
        live.load(Ordering::SeqCst),
        3,
        "unloading a held key must drop its cached expanded key"
    );
    drop(ks);
    assert_eq!(
        live.load(Ordering::SeqCst),
        0,
        "closing the keystore must drop all cached expanded keys"
    );
}

/// Lattice-only pin paths derive and cache only `ML-DSA-87` without computing an unused `SLH-DSA`
/// keypair (A2-11).
#[test]
fn signer_keys_for_receipt_derives_only_lattice_without_slhdsa() {
    let mut ks = Keystore::in_memory();
    ks.set_mldsa87_provider(MlDsa87ProviderId::FastPq);
    let live = ks.test_live_cached_pq_keys();
    let key = ks.generate();
    let other = ks.generate();

    let receipt_keys = ks
        .signer_keys_for_use(&key, SignatureUse::Receipt)
        .expect("kept here");
    assert!(receipt_keys.hash_based.is_none());
    assert_eq!(receipt_keys.lattice.as_ref().map(Vec::len), Some(2_592));
    assert_eq!(ks.test_pq_derivations(&key), Some(1));
    assert!(ks.test_has_pq_cached(&key, PqCacheKey::MlDsa87(MlDsa87ProviderId::FastPq)));
    assert!(
        !ks.test_has_pq_cached(&key, PqCacheKey::SlhDsa),
        "lattice-only signer keys must not derive SLH-DSA"
    );

    // Asking by DualSuite or signing a receipt reuses the cached ML-DSA-87 key.
    assert_eq!(
        ks.signer_keys_for(&key, DualSuite::Ed25519MlDsa87),
        Some(receipt_keys.clone())
    );
    let sig = ks
        .sign_for_use(&key, SignatureUse::Receipt, PURPOSE, MESSAGE)
        .expect("kept here");
    assert_eq!(ks.test_pq_derivations(&key), Some(1));
    assert_eq!(
        verify_verdict_with_provider(
            MlDsa87ProviderId::FastPq,
            &receipt_keys,
            PURPOSE,
            MESSAGE,
            &sig
        ),
        SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87)
    );

    // Full signer_keys reuses the cached ML-DSA-87 entry and derives only SLH-DSA.
    let full = ks.signer_keys(&key).expect("kept here");
    assert_eq!(full.lattice, receipt_keys.lattice);
    assert_eq!(full.hash_based.as_ref().map(Vec::len), Some(64));
    assert_eq!(ks.test_pq_derivations(&key), Some(2));
    assert!(ks.test_has_pq_cached(&key, PqCacheKey::SlhDsa));

    // FrequentAct needs only the classical key and derives no PQ keypair at all.
    let frequent = ks
        .signer_keys_for_use(&other, SignatureUse::FrequentAct)
        .expect("kept here");
    assert_eq!(frequent, SignerKeys::classical_only(ks.public(&other).unwrap()));
    assert_eq!(ks.test_pq_derivations(&other), Some(0));

    drop(ks);
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

/// Group-commit batch roots seed to Ed25519 + SLH-DSA-SHA2-256s via `SignatureUse::ReceiptBatch`,
/// retain Ed25519 + ML-DSA-87 as a selectable dual suite, and reuse the expanded key cache with
/// accurate derivation and per-suite sign counters (P18 / N4=B).
#[test]
fn receipt_batch_use_seeds_slh_dsa_and_allows_ml_dsa_87_with_cached_counts() {
    let mut ks = Keystore::in_memory();
    ks.set_mldsa87_provider(MlDsa87ProviderId::FastPq);
    let live = ks.test_live_cached_pq_keys();
    let key = ks.generate();

    assert_eq!(SEED_BATCH_DUAL_SUITE, DualSuite::Ed25519SlhDsa);
    assert_eq!(
        DualSuite::parse(DualSuite::Ed25519SlhDsa.as_str()),
        Some(DualSuite::Ed25519SlhDsa)
    );
    assert_eq!(
        DualSuite::parse(DualSuite::Ed25519MlDsa87.as_str()),
        Some(DualSuite::Ed25519MlDsa87)
    );
    assert_eq!(DualSuite::parse("ed25519-only"), None);

    // Asking pins for `SignatureUse::ReceiptBatch` derives ONLY SLH-DSA without deriving ML-DSA-87.
    let batch_seed_keys = ks
        .signer_keys_for_use(&key, SignatureUse::ReceiptBatch)
        .expect("kept here");
    assert_eq!(batch_seed_keys.hash_based.as_ref().map(Vec::len), Some(64));
    assert!(batch_seed_keys.lattice.is_none());
    assert_eq!(
        ks.cached_signing_stats(&key),
        Some(CachedSigningStats { pq_derivations: 1, slhdsa_signs: 0, mldsa87_signs: 0 })
    );
    assert!(ks.test_has_pq_cached(&key, PqCacheKey::SlhDsa));
    assert!(!ks.test_has_pq_cached(&key, PqCacheKey::MlDsa87(MlDsa87ProviderId::FastPq)));

    let batch_purpose = Purpose::new("test.secret.receipt_batch");
    let sig_use = ks
        .sign_for_use(&key, SignatureUse::ReceiptBatch, batch_purpose, MESSAGE)
        .expect("seeded batch sign");
    assert_eq!(
        verify_dual_evidence(
            &batch_seed_keys,
            DualSuite::Ed25519SlhDsa,
            batch_purpose,
            MESSAGE,
            &sig_use
        ),
        DualEvidenceVerdict::Verified(DualSuite::Ed25519SlhDsa)
    );
    assert_eq!(
        ks.cached_signing_stats(&key),
        Some(CachedSigningStats { pq_derivations: 1, slhdsa_signs: 1, mldsa87_signs: 0 })
    );

    // Second SLH-DSA batch root via `sign_batch_root` hits warm cache (0 extra derivations, +1 sign).
    let sig_slh = ks
        .sign_batch_root(
            &key,
            DualSuite::Ed25519SlhDsa,
            Some(&batch_seed_keys),
            batch_purpose,
            MESSAGE,
        )
        .expect("cached SLH-DSA batch sign");
    assert_eq!(
        verify_dual_evidence(
            &batch_seed_keys,
            DualSuite::Ed25519SlhDsa,
            batch_purpose,
            MESSAGE,
            &sig_slh
        ),
        DualEvidenceVerdict::Verified(DualSuite::Ed25519SlhDsa)
    );
    assert_eq!(
        ks.cached_signing_stats(&key),
        Some(CachedSigningStats { pq_derivations: 1, slhdsa_signs: 2, mldsa87_signs: 0 })
    );

    // Selectable ML-DSA-87 suite uses its own cached slot and counts independently.
    let full_pins = ks.signer_keys(&key).expect("kept here");
    assert_eq!(
        ks.cached_signing_stats(&key),
        Some(CachedSigningStats { pq_derivations: 2, slhdsa_signs: 2, mldsa87_signs: 0 })
    );
    let _ = take_last_mldsa87_sign_provider();
    let sig_ml = ks
        .sign_batch_root(&key, DualSuite::Ed25519MlDsa87, Some(&full_pins), batch_purpose, MESSAGE)
        .expect("cached ML-DSA-87 batch sign");
    assert_eq!(take_last_mldsa87_sign_provider(), Some(MlDsa87ProviderId::FastPq));
    assert_eq!(
        verify_dual_evidence_with_provider(
            MlDsa87ProviderId::RustCrypto,
            &full_pins,
            DualSuite::Ed25519MlDsa87,
            batch_purpose,
            MESSAGE,
            &sig_ml
        ),
        DualEvidenceVerdict::Verified(DualSuite::Ed25519MlDsa87)
    );
    assert_eq!(
        ks.cached_signing_stats(&key),
        Some(CachedSigningStats { pq_derivations: 2, slhdsa_signs: 2, mldsa87_signs: 1 })
    );

    drop(ks);
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

/// Requiring valid evidence for BOTH parts of a dual suite: missing pin, mismatched pin, unknown
/// key, or failed draw yields an explicit unavailable result and never silently substitutes format 1
/// or another suite; tampering either the classical part or the post-quantum part fails verification.
#[test]
fn dual_batch_signing_and_evidence_never_silently_substitute_on_missing_pin_or_failed_draw() {
    let mut ks = Keystore::in_memory();
    let (key, other) = (ks.generate(), ks.generate());
    let full_pins = ks.signer_keys(&key).expect("kept here");
    let slh_only_pins = ks
        .signer_keys_for(&key, DualSuite::Ed25519SlhDsa)
        .expect("kept here");
    let ml_only_pins = ks
        .signer_keys_for(&key, DualSuite::Ed25519MlDsa87)
        .expect("kept here");
    let classical_only_pins = SignerKeys::classical_only(full_pins.classical);
    let other_pins = ks.signer_keys(&other).expect("kept here");

    let batch_purpose = Purpose::new("test.secret.receipt_batch.strict");
    let unknown_handle = crate::KeyHandle(Id::of(batch_purpose, &[b"not kept"]));

    // Missing key, missing pin, cross-suite pin, malformed pin, wrong signer, failed draw.
    assert_eq!(
        ks.sign_batch_root(
            &unknown_handle,
            DualSuite::Ed25519SlhDsa,
            Some(&full_pins),
            batch_purpose,
            MESSAGE,
        ),
        Err(DualSignUnavailable::KeyNotKept)
    );
    for suite in BATCH_SELECTABLE_SUITES {
        assert_eq!(
            ks.sign_batch_root(&key, suite, None, batch_purpose, MESSAGE),
            Err(DualSignUnavailable::MissingPin(suite))
        );
        assert_eq!(
            ks.sign_batch_root(&key, suite, Some(&classical_only_pins), batch_purpose, MESSAGE),
            Err(DualSignUnavailable::MissingPin(suite))
        );
        assert_eq!(
            ks.sign_batch_root(&key, suite, Some(&other_pins), batch_purpose, MESSAGE),
            Err(DualSignUnavailable::SignerMismatch)
        );
    }
    // Pin holding ONLY lattice must not substitute for SLH-DSA, and vice versa.
    assert_eq!(
        ks.sign_batch_root(
            &key,
            DualSuite::Ed25519SlhDsa,
            Some(&ml_only_pins),
            batch_purpose,
            MESSAGE,
        ),
        Err(DualSignUnavailable::MissingPin(DualSuite::Ed25519SlhDsa))
    );
    assert_eq!(
        ks.sign_batch_root(
            &key,
            DualSuite::Ed25519MlDsa87,
            Some(&slh_only_pins),
            batch_purpose,
            MESSAGE,
        ),
        Err(DualSignUnavailable::MissingPin(DualSuite::Ed25519MlDsa87))
    );
    // Right classical key with another key's PQ pin must fail with SignerMismatch.
    let swapped_pq = SignerKeys {
        classical: full_pins.classical,
        hash_based: other_pins.hash_based.clone(),
        lattice: other_pins.lattice.clone(),
    };
    assert_eq!(
        ks.sign_batch_root(
            &key,
            DualSuite::Ed25519SlhDsa,
            Some(&swapped_pq),
            batch_purpose,
            MESSAGE,
        ),
        Err(DualSignUnavailable::SignerMismatch)
    );
    // Malformed PQ pin bytes yield MissingPin rather than substituting.
    let malformed = SignerKeys {
        classical: full_pins.classical,
        hash_based: Some(vec![0u8; 7]),
        lattice: Some(vec![0u8; 7]),
    };
    assert_eq!(
        ks.sign_batch_root(
            &key,
            DualSuite::Ed25519SlhDsa,
            Some(&malformed),
            batch_purpose,
            MESSAGE,
        ),
        Err(DualSignUnavailable::MissingPin(DualSuite::Ed25519SlhDsa))
    );

    // Failed RNG draw yields DrawFailed and does not increment sign counters.
    let before_stats = ks.cached_signing_stats(&key).expect("kept here");
    let mut failing = |_: &mut [u8]| Err(leaf_crypto::Error::Rng);
    assert_eq!(
        ks.sign_batch_root_from(
            &key,
            DualSuite::Ed25519SlhDsa,
            Some(&full_pins),
            batch_purpose,
            MESSAGE,
            &mut failing,
        ),
        Err(DualSignUnavailable::DrawFailed)
    );
    assert_eq!(
        ks.sign_batch_root_from(
            &key,
            DualSuite::Ed25519MlDsa87,
            Some(&full_pins),
            batch_purpose,
            MESSAGE,
            &mut failing,
        ),
        Err(DualSignUnavailable::DrawFailed)
    );
    assert_eq!(
        ks.cached_signing_stats(&key).expect("kept here").total_dual_signs(),
        before_stats.total_dual_signs(),
        "failed draws must not count as completed signatures"
    );

    // Verification evidence: missing PQ pin yields MissingPin (never Verified); classical-only,
    // wrong suite, or corruption of EITHER classical or PQ part yields Refused.
    let legacy = ks.sign(&key, batch_purpose, MESSAGE).expect("legacy format 1");
    for suite in BATCH_SELECTABLE_SUITES {
        assert_eq!(
            verify_dual_evidence(&full_pins, suite, batch_purpose, MESSAGE, &legacy),
            DualEvidenceVerdict::Refused,
            "format-1 classical-only must never verify as dual evidence"
        );
        let sig = ks
            .sign_batch_root(&key, suite, Some(&full_pins), batch_purpose, MESSAGE)
            .expect("valid dual batch sig");
        assert_eq!(
            verify_dual_evidence(&full_pins, suite, batch_purpose, MESSAGE, &sig),
            DualEvidenceVerdict::Verified(suite)
        );
        let other_suite = match suite {
            DualSuite::Ed25519SlhDsa => DualSuite::Ed25519MlDsa87,
            DualSuite::Ed25519MlDsa87 => DualSuite::Ed25519SlhDsa,
        };
        assert_eq!(
            verify_dual_evidence(&full_pins, other_suite, batch_purpose, MESSAGE, &sig),
            DualEvidenceVerdict::Refused,
            "wrong expected suite must be refused"
        );
        assert_eq!(
            verify_dual_evidence(&classical_only_pins, suite, batch_purpose, MESSAGE, &sig),
            DualEvidenceVerdict::MissingPin(suite)
        );
        // Corrupt the PQ part (last byte) while classical part stays valid.
        let mut bad_pq = sig.to_stored();
        *bad_pq.last_mut().expect("pq byte") ^= 0x80;
        let bad_pq_sig = Signature::from_stored(&bad_pq).expect("stored");
        assert!(
            classical_part_verifies(&full_pins.classical, batch_purpose, MESSAGE, &bad_pq_sig),
            "classical part remains intact when only PQ byte is flipped"
        );
        assert_eq!(
            verify_dual_evidence(&full_pins, suite, batch_purpose, MESSAGE, &bad_pq_sig),
            DualEvidenceVerdict::Refused
        );
        // Corrupt the classical Ed25519 signature bytes (first entry's signature body) while PQ stays valid.
        let parsed = leaf_crypto::SignatureRecord::parse(sig.record()).expect("record");
        let leaf_crypto::RecordBody::Signatures(entries) = parsed.body() else {
            panic!("expected signatures body");
        };
        let ed_sig = &entries[0].signature;
        let stored = sig.to_stored();
        let ed_pos = stored
            .windows(ed_sig.len())
            .position(|w| w == ed_sig.as_slice())
            .expect("locate classical signature bytes");
        let mut bad_ed = stored;
        bad_ed[ed_pos] ^= 0x01;
        let bad_ed_sig = Signature::from_stored(&bad_ed).expect("stored");
        assert!(
            !classical_part_verifies(&full_pins.classical, batch_purpose, MESSAGE, &bad_ed_sig),
            "classical part must fail after classical byte flip"
        );
        assert_eq!(
            verify_dual_evidence(&full_pins, suite, batch_purpose, MESSAGE, &bad_ed_sig),
            DualEvidenceVerdict::Refused
        );
        // A forged classical signature with missing PQ pin is Refused (not MissingPin).
        assert_eq!(
            verify_dual_evidence(&classical_only_pins, suite, batch_purpose, MESSAGE, &bad_ed_sig),
            DualEvidenceVerdict::Refused
        );
    }
}
