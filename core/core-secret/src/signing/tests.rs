//! Deterministic cache parity, provider isolation and key lifetime checks.
use super::*;
use crate::Keystore;
use DualSuite::{Ed25519MlDsa87 as ML, Ed25519SlhDsa as SLH};
use MlDsa87ProviderId::{FastPq, RustCrypto};
use SignatureUse::{Receipt, ReceiptBatch, Root};

const PURPOSE: Purpose = Purpose::new("test.secret.signing");
const MESSAGE: &[u8] = b"an act's canonical bytes";

#[test]
fn a_format_2_signature_is_judged_against_the_pinned_post_quantum_key_alone() {
    let mut ks = Keystore::in_memory();
    let (key, other) = (ks.generate(), ks.generate());
    let keys = ks.signer_keys(&key).expect("kept here");
    let signature = ks
        .sign_for_use(&key, SignatureUse::Receipt, PURPOSE, MESSAGE)
        .expect("kept here");
    let refused = |keys: &SignerKeys, purpose, message: &[u8], signature: &Signature| {
        verify_verdict(keys, purpose, message, signature) == SignatureVerdict::Refused
    };
    assert!(refused(
        &SignerKeys::classical_only(keys.classical),
        PURPOSE,
        MESSAGE,
        &signature
    ));
    let swapped = SignerKeys {
        lattice: ks.signer_keys(&other).expect("kept here").lattice,
        ..keys.clone()
    };
    assert!(refused(&swapped, PURPOSE, MESSAGE, &signature));
    assert!(refused(
        &keys,
        Purpose::new("test.secret.signing.other"),
        MESSAGE,
        &signature
    ));
    assert!(refused(&keys, PURPOSE, b"another act", &signature));

    // The forger holds the classical key alone: a seed of its own, the real signer's pins.
    let seed = [7; 32];
    let public = crate::public_of(&seed);
    let pinned = signer_keys_of(&seed, &public);
    assert_eq!(
        verify_verdict(
            &pinned,
            PURPOSE,
            MESSAGE,
            &sign_dual(
                &seed,
                &public,
                DualSuite::Ed25519SlhDsa,
                PURPOSE,
                MESSAGE,
                &mut getrandom::SysRng
            )
            .expect("signs")
        ),
        SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa)
    );
    let signer = public.id().to_stored();
    let classical = leaf_crypto::SigningKey::ed25519_from_seed(&seed);
    let classical_alone = leaf_crypto::sign(
        SuiteId::SIG_ED25519_V1,
        crate::RECORD_PURPOSE,
        crate::RECORD_EPOCH,
        &signer,
        &signed_bytes_dual(PURPOSE, MESSAGE),
        &[(&signer[..], &classical)],
        &mut getrandom::SysRng,
    )
    .expect("signs");
    assert!(
        refused(
            &pinned,
            PURPOSE,
            MESSAGE,
            &Signature::of_format(SIGNATURE_FORMAT_DUAL, classical_alone.to_bytes())
        ),
        "a classical record alone is no format 2"
    );
    let legacy = ks.sign(&key, PURPOSE, MESSAGE).expect("kept here");
    assert!(refused(
        &keys,
        PURPOSE,
        MESSAGE,
        &Signature::of_format(SIGNATURE_FORMAT_DUAL, legacy.record().to_vec())
    ));
    let mut changed = signature.to_stored();
    *changed.last_mut().expect("a byte") ^= 1;
    assert!(refused(
        &keys,
        PURPOSE,
        MESSAGE,
        &Signature::from_stored(&changed).expect("a format byte")
    ));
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

#[test]
fn cached_dual_sign_matches_uncached_golden_signature_and_respects_provider() {
    fn assert_zeroize_send_sync<T: ZeroizeOnDrop + Send + Sync>() {}
    assert_zeroize_send_sync::<ExpandedSigningCache>();
    assert_zeroize_send_sync::<CachedPqKey>();

    let seed = [0x42; 32];
    let mut ks = Keystore::in_memory();
    let live = ks.test_live_cached_pq_keys();
    assert_eq!(live.load(Ordering::SeqCst), 0);
    let key = ks.test_insert_seed(seed);
    let public = ks.public(&key).unwrap();
    let pinned = signer_keys_of(&seed, &public);
    let derivations = |ks: &Keystore| ks.cached_signing_stats(&key).unwrap().pq_derivations;
    assert_eq!(derivations(&ks), 0);
    assert_eq!(live.load(Ordering::SeqCst), 0);

    for (use_of, suite, provider, draw, count) in [
        (Receipt, ML, Some(FastPq), 11, 1),
        (Receipt, ML, Some(RustCrypto), 13, 2),
        (Root, SLH, None, 14, 3),
    ] {
        if let Some(p) = provider {
            ks.set_mldsa87_provider(p);
        }
        let mut next = deterministic_draw(draw);
        let golden = sign_dual_with(
            &seed,
            &public,
            suite,
            PURPOSE,
            MESSAGE,
            provider,
            &mut crate::envelope::DrawRng(&mut next),
        )
        .unwrap();
        for stage in ["cold", "warm"] {
            let _ = take_last_mldsa87_sign_provider();
            let signed = sign_cached_det(&ks, &key, use_of, draw);
            if provider.is_some() {
                assert_eq!(take_last_mldsa87_sign_provider(), provider);
            }
            assert_eq!(derivations(&ks), count, "{stage} {provider:?}");
            assert_eq!(
                signed.to_stored(),
                golden.to_stored(),
                "{stage} {provider:?}"
            );
            let verdict = match provider {
                Some(p) => verify_verdict_with_provider(p, &pinned, PURPOSE, MESSAGE, &signed),
                None => verify_verdict(&pinned, PURPOSE, MESSAGE, &signed),
            };
            assert_eq!(verdict, SignatureVerdict::Dual(suite));
        }
        assert_eq!(live.load(Ordering::SeqCst), count);
        for (i, slot) in [
            PqCacheKey::MlDsa87(FastPq),
            PqCacheKey::MlDsa87(RustCrypto),
            PqCacheKey::SlhDsa,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(ks.test_has_pq_cached(&key, slot), i < count);
        }
        if provider == Some(FastPq) {
            let fresh = sign_cached_det(&ks, &key, Receipt, 12);
            assert_ne!(fresh.to_stored(), golden.to_stored());
            assert_eq!(
                verify_verdict_with_provider(FastPq, &pinned, PURPOSE, MESSAGE, &fresh),
                SignatureVerdict::Dual(ML)
            );
            assert_eq!(derivations(&ks), 1);
        }
    }

    let mut scoped = Keystore::in_memory();
    let scoped_live = scoped.test_live_cached_pq_keys();
    let scoped_key = scoped.test_insert_seed([0x55; 32]);
    assert_eq!(scoped.mldsa87_provider(), None);
    for (provider, draw, count) in [(RustCrypto, 21, 1), (FastPq, 22, 2)] {
        with_mldsa87_provider(provider, || {
            let _ = take_last_mldsa87_sign_provider();
            let _ = sign_cached_det(&scoped, &scoped_key, Receipt, draw);
            assert_eq!(take_last_mldsa87_sign_provider(), Some(provider));
        });
        assert_eq!(
            scoped
                .cached_signing_stats(&scoped_key)
                .unwrap()
                .pq_derivations,
            count
        );
        assert_eq!(scoped_live.load(Ordering::SeqCst), count);
    }
    drop(scoped);
    assert_eq!(scoped_live.load(Ordering::SeqCst), 0);

    let (kit_auth, _) = ks.hold_kit(&[0x99; 32]);
    for draw in [31, 32] {
        let _ = sign_cached_det(&ks, &kit_auth, Receipt, draw);
        assert_eq!(live.load(Ordering::SeqCst), 4);
        if draw == 31 {
            let _ = ks.hold_kit(&[0x99; 32]);
        } else {
            ks.let_kit_go();
        }
        assert_eq!(live.load(Ordering::SeqCst), 3);
    }
    drop(ks);
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

#[test]
fn receipt_and_batch_caches_derive_only_the_required_pins() {
    let mut ks = Keystore::in_memory();
    ks.set_mldsa87_provider(FastPq);
    let live = ks.test_live_cached_pq_keys();
    let other = ks.generate();
    let frequent = ks
        .signer_keys_for_use(&other, SignatureUse::FrequentAct)
        .unwrap();
    assert_eq!(
        frequent,
        SignerKeys::classical_only(ks.public(&other).unwrap())
    );
    assert_eq!(ks.cached_signing_stats(&other).unwrap().pq_derivations, 0);

    for (use_of, suite) in [(Receipt, ML), (ReceiptBatch, SLH)] {
        let key = ks.generate();
        let stats = |derived, hash, lattice| {
            let actual = ks.cached_signing_stats(&key).unwrap();
            assert_eq!(
                (
                    actual.pq_derivations,
                    actual.slhdsa_signs,
                    actual.mldsa87_signs
                ),
                (derived, hash, lattice)
            );
        };
        let pins = ks.signer_keys_for_use(&key, use_of).unwrap();
        assert_eq!(
            pins.hash_based.as_ref().map(Vec::len),
            (suite == SLH).then_some(64)
        );
        assert_eq!(
            pins.lattice.as_ref().map(Vec::len),
            (suite == ML).then_some(2592)
        );
        assert_eq!(
            ks.test_has_pq_cached(&key, PqCacheKey::SlhDsa),
            suite == SLH
        );
        assert_eq!(
            ks.test_has_pq_cached(&key, PqCacheKey::MlDsa87(FastPq)),
            suite == ML
        );
        stats(1, 0, 0);
        assert_eq!(ks.signer_keys_for(&key, suite).as_ref(), Some(&pins));
        if suite == ML {
            let sig = ks.sign_for_use(&key, Receipt, PURPOSE, MESSAGE).unwrap();
            stats(1, 0, 1);
            assert_eq!(
                verify_verdict_with_provider(FastPq, &pins, PURPOSE, MESSAGE, &sig),
                SignatureVerdict::Dual(ML)
            );
            let full = ks.signer_keys(&key).unwrap();
            assert_eq!(full.lattice, pins.lattice);
            assert_eq!(full.hash_based.unwrap().len(), 64);
            stats(2, 0, 1);
            assert!(ks.test_has_pq_cached(&key, PqCacheKey::SlhDsa));
            continue;
        }

        let purpose = Purpose::new("test.secret.receipt_batch");
        let verified = |sig: &crate::Signature| {
            assert_eq!(
                verify_dual_evidence(&pins, SLH, purpose, MESSAGE, sig),
                DualEvidenceVerdict::Verified(SLH)
            )
        };
        verified(
            &ks.sign_for_use(&key, ReceiptBatch, purpose, MESSAGE)
                .unwrap(),
        );
        stats(1, 1, 0);
        verified(
            &ks.sign_batch_root(&key, SLH, Some(&pins), purpose, MESSAGE)
                .unwrap(),
        );
        stats(1, 2, 0);

        let full = ks.signer_keys(&key).unwrap();
        stats(2, 2, 0);
        let _ = take_last_mldsa87_sign_provider();
        let sig = ks
            .sign_batch_root(&key, ML, Some(&full), purpose, MESSAGE)
            .unwrap();
        assert_eq!(take_last_mldsa87_sign_provider(), Some(FastPq));
        assert_eq!(
            verify_dual_evidence_with_provider(RustCrypto, &full, ML, purpose, MESSAGE, &sig),
            DualEvidenceVerdict::Verified(ML)
        );
        stats(2, 2, 1);
    }
    drop(ks);
    assert_eq!(live.load(Ordering::SeqCst), 0);
}
