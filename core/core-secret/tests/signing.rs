//! Public signature and receipt contracts. Both record formats remain readable.
use core_base::fingerprint::{Id, Purpose};
use core_secret::signing::{
    BATCH_SELECTABLE_SUITES, DualEvidenceVerdict, DualSignUnavailable, DualSuite,
    DualSuite::{Ed25519MlDsa87 as ML, Ed25519SlhDsa as SLH},
    MlDsa87ProviderId::{FastPq, RustCrypto},
    SEED_BATCH_DUAL_SUITE, SIGNATURE_FORMAT_DUAL, SIGNATURE_RULES, SignaturePart, SignatureUse,
    SignatureVerdict, SignerKeys, classical_part_verifies, rule_of,
    take_last_mldsa87_sign_provider, take_last_mldsa87_verify_provider, verify_dual_evidence,
    verify_verdict, verify_verdict_with_provider,
};
use core_secret::{KeyHandle, Keystore, SIGNATURE_FORMAT, Signature, verify, words};

const PURPOSE: Purpose = Purpose::new("test.secret.signing");
const MESSAGE: &[u8] = b"an act's canonical bytes";

#[test]
fn format_1_is_a_legacy_classical_only_mark_and_never_equals_format_2() {
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let keys = ks.signer_keys(&key).expect("kept here");
    let legacy = ks.sign(&key, PURPOSE, MESSAGE).expect("kept here");
    let receipt = ks
        .sign_for_use(&key, SignatureUse::Receipt, PURPOSE, MESSAGE)
        .expect("kept here");
    let root = ks
        .sign_for_use(&key, SignatureUse::Root, PURPOSE, MESSAGE)
        .expect("kept here");
    let verdicts = [&legacy, &receipt, &root]
        .map(|signature| verify_verdict(&keys, PURPOSE, MESSAGE, signature));
    assert_eq!(
        verdicts,
        [
            SignatureVerdict::LegacyClassicalOnly,
            SignatureVerdict::Dual(ML),
            SignatureVerdict::Dual(SLH)
        ]
    );
    assert_eq!(
        verdicts.map(|v| v.format()),
        [
            Some(SIGNATURE_FORMAT),
            Some(SIGNATURE_FORMAT_DUAL),
            Some(SIGNATURE_FORMAT_DUAL)
        ]
    );
    assert_eq!(verdicts.map(|v| v.is_legacy()), [true, false, false]);
    assert_eq!(verdicts[0].parts(), &[SignaturePart::Classical]);
    assert_eq!(
        verdicts[1].parts(),
        &[SignaturePart::Classical, SignaturePart::Lattice],
        "a receipt names the parts that signed it"
    );
    let meets = |use_of| verdicts.map(|v| v.meets(rule_of(use_of)));
    assert_eq!(meets(SignatureUse::FrequentAct), [true, true, true]);
    assert_eq!(meets(SignatureUse::Receipt), [false, true, false]);
    for rare in [
        SignatureUse::Root,
        SignatureUse::PolicyAct,
        SignatureUse::MarkList,
    ] {
        assert_eq!(meets(rare), [false, false, true], "{rare:?}");
    }
    assert!(verify(&keys.classical, PURPOSE, MESSAGE, &legacy));
    assert!(
        !verify(&keys.classical, PURPOSE, MESSAGE, &receipt),
        "a format-2 signature is not checked by its classical part alone"
    );
    assert_eq!(
        ks.sign_for_use(&key, SignatureUse::FrequentAct, PURPOSE, MESSAGE)
            .map(|s| s.format()),
        Some(SIGNATURE_FORMAT)
    );
}

#[test]
fn the_post_quantum_keys_come_from_the_kept_seed_and_survive_a_reopen() {
    let dir = tempfile::tempdir().expect("a folder");
    let (key, keys) = {
        let mut ks = Keystore::open(dir.path()).expect("opens");
        let key = ks.try_generate().expect("saved");
        (key, ks.signer_keys(&key).expect("kept here"))
    };
    let files = || {
        std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (entry.file_name(), std::fs::read(entry.path()).unwrap())
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = files();
    let ks = Keystore::open(dir.path()).expect("opens again");
    assert_eq!(ks.signer_keys(&key), Some(keys.clone()));
    assert_eq!(
        (
            keys.hash_based.as_ref().map(Vec::len),
            keys.lattice.as_ref().map(Vec::len)
        ),
        (Some(64), Some(2_592))
    );
    let signature = ks
        .sign_for_use(&key, SignatureUse::Receipt, PURPOSE, MESSAGE)
        .expect("kept here");
    assert_eq!(
        verify_verdict(&keys, PURPOSE, MESSAGE, &signature),
        SignatureVerdict::Dual(ML)
    );
    drop(ks);
    assert_eq!(files(), before, "signing in format 2 writes nothing");
}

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
        let written = rule
            .written
            .map_or(&[SignaturePart::Classical][..], DualSuite::parts);
        assert!(
            rule.needs.iter().all(|part| written.contains(part)),
            "{:?} writes what it needs",
            rule.use_of
        );
    }
    assert_eq!(rule_of(PolicyAct).written, Some(SLH));
    assert_eq!(rule_of(Receipt).written, Some(ML));
    assert_eq!(rule_of(ReceiptBatch).written, Some(SLH));
    assert_eq!(
        rule_of(ReceiptBatch).needs,
        &[SignaturePart::Classical, SignaturePart::HashBased]
    );
    assert_eq!(rule_of(FrequentAct).written, None);
}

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
    let signature = ks
        .sign_for_use_from(&key, SignatureUse::Receipt, PURPOSE, MESSAGE, &mut draw)
        .expect("signed");
    assert!(drawn > 0, "the hedge came from the host's draw");
    assert_eq!(
        verify_verdict(&keys, PURPOSE, MESSAGE, &signature),
        SignatureVerdict::Dual(ML)
    );
    let mut failing = |_: &mut [u8]| Err(leaf_crypto::Error::Rng);
    assert_eq!(
        ks.sign_for_use_from(&key, SignatureUse::Receipt, PURPOSE, MESSAGE, &mut failing),
        None
    );
    assert!(
        ks.sign_for_use_from(
            &key,
            SignatureUse::FrequentAct,
            PURPOSE,
            MESSAGE,
            &mut failing
        )
        .is_some(),
        "format 1 draws nothing"
    );
}

#[test]
fn receipt_signed_by_either_mldsa87_provider_verifies_under_the_other() {
    let mut first = Keystore::in_memory();
    let mut second = Keystore::in_memory();
    let a = first.generate();
    let b = second.generate();
    assert_eq!(first.mldsa87_provider(), None);
    first.set_mldsa87_provider(RustCrypto);
    let original = first.signer_keys(&a).unwrap();
    second.set_mldsa87_provider(FastPq);
    assert_eq!(first.mldsa87_provider(), Some(RustCrypto));
    for (ks, key, writer, reader) in [
        (&mut first, &a, RustCrypto, FastPq),
        (&mut second, &b, FastPq, RustCrypto),
    ] {
        assert_eq!(ks.mldsa87_provider(), Some(writer));
        let pins = ks.signer_keys(key).unwrap();
        let _ = take_last_mldsa87_sign_provider();
        let sig = ks
            .sign_for_use(key, SignatureUse::Receipt, PURPOSE, MESSAGE)
            .unwrap();
        assert_eq!(take_last_mldsa87_sign_provider(), Some(writer));
        ks.set_mldsa87_provider(reader);
        assert_eq!(ks.signer_keys(key).as_ref(), Some(&pins));
        let _ = take_last_mldsa87_verify_provider();
        assert_eq!(
            verify_verdict_with_provider(reader, &pins, PURPOSE, MESSAGE, &sig),
            SignatureVerdict::Dual(ML)
        );
        assert_eq!(take_last_mldsa87_verify_provider(), Some(reader));
    }
    assert_eq!(first.signer_keys(&a), Some(original));
}

#[test]
fn dual_batch_signing_and_evidence_never_silently_substitute_on_missing_pin_or_failed_draw() {
    use DualEvidenceVerdict::{Refused, Verified};
    use DualSignUnavailable::{DrawFailed, KeyNotKept, MissingPin, SignerMismatch};
    let mut ks = Keystore::in_memory();
    let (key, other) = (ks.generate(), ks.generate());
    let full = ks.signer_keys(&key).unwrap();
    let classical = SignerKeys::classical_only(full.classical);
    let other = ks.signer_keys(&other).unwrap();
    let swapped = SignerKeys {
        classical: full.classical,
        ..other.clone()
    };
    let malformed = SignerKeys {
        classical: full.classical,
        hash_based: Some(vec![0; 7]),
        lattice: Some(vec![0; 7]),
    };
    let purpose = Purpose::new("test.secret.receipt_batch.strict");
    let unknown = KeyHandle(Id::of(purpose, &[b"not kept"]));
    let legacy = ks.sign(&key, purpose, MESSAGE).unwrap();

    assert_eq!(SEED_BATCH_DUAL_SUITE, SLH);
    assert_eq!(BATCH_SELECTABLE_SUITES, [SLH, ML]);
    assert_eq!(DualSuite::parse("ed25519-only"), None);
    for (suite, alternate) in [(SLH, ML), (ML, SLH)] {
        assert_eq!(DualSuite::parse(suite.as_str()), Some(suite));
        let opposite = ks.signer_keys_for(&key, alternate).unwrap();
        let issue = |key, pins| ks.sign_batch_root(key, suite, pins, purpose, MESSAGE);
        assert_eq!(issue(&unknown, Some(&full)), Err(KeyNotKept));
        for pins in [None, Some(&classical), Some(&opposite), Some(&malformed)] {
            assert_eq!(issue(&key, pins), Err(MissingPin(suite)));
        }
        for pins in [&swapped, &other] {
            assert_eq!(issue(&key, Some(pins)), Err(SignerMismatch));
        }
        let count = || ks.cached_signing_stats(&key).unwrap().total_dual_signs();
        let before = count();
        let mut fail = |_: &mut [u8]| Err(leaf_crypto::Error::Rng);
        assert_eq!(
            ks.sign_batch_root_from(&key, suite, Some(&full), purpose, MESSAGE, &mut fail),
            Err(DrawFailed)
        );
        assert_eq!(
            ks.sign_dual_suite_from(&key, suite, purpose, MESSAGE, &mut fail),
            Err(DrawFailed)
        );
        assert_eq!(count(), before);

        let check = |pins: &SignerKeys, suite, sig: &Signature| {
            verify_dual_evidence(pins, suite, purpose, MESSAGE, sig)
        };
        let direct = ks.sign_dual_suite(&key, suite, purpose, MESSAGE).unwrap();
        assert_eq!(check(&full, suite, &direct), Verified(suite));
        let sig = issue(&key, Some(&full)).unwrap();
        assert_eq!(check(&full, suite, &legacy), Refused);
        assert_eq!(check(&full, suite, &sig), Verified(suite));
        assert_eq!(check(&full, alternate, &sig), Refused);
        assert_eq!(
            check(&classical, suite, &sig),
            DualEvidenceVerdict::MissingPin(suite)
        );

        let stored = sig.to_stored();
        let parsed = leaf_crypto::SignatureRecord::parse(&stored[1..]).unwrap();
        let leaf_crypto::RecordBody::Signatures(entries) = parsed.body() else {
            panic!("expected signatures body");
        };
        let ed = &entries[0].signature;
        let at = stored
            .windows(ed.len())
            .position(|w| w == ed.as_slice())
            .unwrap();
        for (offset, mask, valid_classical) in [(stored.len() - 1, 0x80, true), (at, 1, false)] {
            let mut changed = stored.clone();
            changed[offset] ^= mask;
            let invalid = Signature::from_stored(&changed).unwrap();
            assert_eq!(
                classical_part_verifies(&full.classical, purpose, MESSAGE, &invalid),
                valid_classical
            );
            assert_eq!(check(&full, suite, &invalid), Refused);
            if !valid_classical {
                assert_eq!(check(&classical, suite, &invalid), Refused);
            }
        }
    }
}

#[test]
fn bind_fresh_folder_persists_in_memory_key_and_refuses_occupied_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut ks = Keystore::in_memory();
    let handle = ks.generate();
    let original = ks.public(&handle).unwrap();
    ks.bind_fresh_folder(dir.path()).unwrap();
    drop(ks);

    let stored = || Keystore::read(dir.path()).unwrap().public(&handle);
    assert_eq!(stored(), Some(original));
    let mut other = Keystore::in_memory();
    let _ = other.generate();
    let refusal = other.bind_fresh_folder(dir.path()).unwrap_err();
    assert_eq!(refusal.word, words::KEYSTORE_IO);
    assert_eq!(stored(), Some(original));
}
