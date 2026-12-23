//! Dedicated fresh-process integration test proving atomic global ML-DSA-87 provider state:
//! calling `activate_mldsa87_provider_with_kat(FastPq, |_| Err(...))` BEFORE any
//! `mldsa87_startup_status()` call atomically latches `RustCrypto` as both the active provider
//! and startup status so subsequent `active_mldsa87_provider()`, `mldsa87_startup_status()`,
//! `SigningKey::mldsa87_from_seed`, and `SignatureRecord::verify` stay on `RustCrypto` and never
//! revert to `FastPq` or run `fastpq`'s self-test.

use leaf_crypto::{
    MLDSA87_FIRST_PROVIDER_TARGET, MlDsa87ProviderId, SigPurpose, SignatureRecord, SigningKey,
    SuiteId, VerifyPolicy, VerifyingKey, activate_mldsa87_provider_with_kat,
    active_mldsa87_provider, fastpq_kat_has_run, mldsa87_startup_status, rustcrypto_kat_has_run,
    sign, take_last_mldsa87_sign_provider, take_last_mldsa87_verify_provider,
    with_mldsa87_provider,
};

#[test]
fn injected_fastpq_kat_failure_before_startup_latches_rustcrypto() {
    assert!(
        !fastpq_kat_has_run(),
        "fresh process must not have run fastpq KAT yet"
    );
    assert!(
        !rustcrypto_kat_has_run(),
        "fresh process must not have run rustcrypto KAT yet"
    );

    let failed = activate_mldsa87_provider_with_kat(MlDsa87ProviderId::FastPq, |id| {
        assert_eq!(id, MlDsa87ProviderId::FastPq);
        Err("injected".to_string())
    });
    assert_eq!(failed.requested, MlDsa87ProviderId::FastPq);
    assert_eq!(failed.serving, MlDsa87ProviderId::RustCrypto);
    assert_eq!(failed.target, MLDSA87_FIRST_PROVIDER_TARGET);
    assert!(
        failed
            .fallback_reason
            .as_deref()
            .is_some_and(|r| r.contains("injected")),
        "fallback reason must name the injected failure: {:?}",
        failed.fallback_reason
    );
    assert!(
        rustcrypto_kat_has_run(),
        "fallback to RustCrypto must run RustCrypto's KAT"
    );
    assert!(
        !fastpq_kat_has_run(),
        "injected FastPq KAT failure must not execute real fastpq self-test"
    );

    // Calling active_mldsa87_provider() and mldsa87_startup_status() must stay latched on
    // RustCrypto and must never re-initialize global state to FastPq.
    assert_eq!(active_mldsa87_provider(), MlDsa87ProviderId::RustCrypto);
    let startup = mldsa87_startup_status();
    assert_eq!(*startup, failed);
    assert_eq!(startup.serving, MlDsa87ProviderId::RustCrypto);
    assert_eq!(active_mldsa87_provider(), MlDsa87ProviderId::RustCrypto);
    assert!(!fastpq_kat_has_run());

    // Subsequent key generation, signing, and verification must all stay on RustCrypto.
    let ed = SigningKey::ed25519_from_seed(&[0x11u8; 32]);
    let mldsa = SigningKey::mldsa87_from_seed(&[0x22u8; 32]);
    assert_eq!(
        mldsa.mldsa87_provider(),
        Some(MlDsa87ProviderId::RustCrypto),
        "SigningKey::mldsa87_from_seed must stay on RustCrypto after fallback latch"
    );

    let suite = SuiteId::SIG_DUAL_ED25519_MLDSA87_V1;
    let signer = b"latch-signer";
    let subject = b"latch-subject";
    let ed_id = b"ed-1";
    let mldsa_id = b"mldsa-1";
    let _ = take_last_mldsa87_sign_provider();
    let record_bytes = sign(
        suite,
        SigPurpose::Receipt,
        1,
        signer,
        subject,
        &[(ed_id.as_slice(), &ed), (mldsa_id.as_slice(), &mldsa)],
        &mut getrandom::SysRng,
    )
    .expect("sign")
    .to_bytes();
    assert_eq!(
        take_last_mldsa87_sign_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );

    let ed_vk = ed.verifying_key();
    let mldsa_vk =
        VerifyingKey::from_bytes(SuiteId::SIG_MLDSA87_V1, &mldsa.verifying_key().to_bytes())
            .expect("vk");
    let policy = VerifyPolicy {
        suite,
        purpose: SigPurpose::Receipt,
        signer,
        min_epoch: 1,
    };
    let parsed = SignatureRecord::parse(&record_bytes).expect("parse");
    let _ = take_last_mldsa87_verify_provider();
    parsed
        .verify(
            subject,
            &policy,
            &[(ed_id.as_slice(), &ed_vk), (mldsa_id.as_slice(), &mldsa_vk)],
        )
        .expect("verify under latched RustCrypto");
    assert_eq!(
        take_last_mldsa87_verify_provider(),
        Some(MlDsa87ProviderId::RustCrypto)
    );

    // A thread-local scope temporarily overrides active_mldsa87_provider() without mutating
    // the latched process-global state or running FastPq's KAT.
    with_mldsa87_provider(MlDsa87ProviderId::FastPq, || {
        assert_eq!(active_mldsa87_provider(), MlDsa87ProviderId::FastPq);
        let _ = take_last_mldsa87_verify_provider();
        parsed
            .verify(
                subject,
                &policy,
                &[(ed_id.as_slice(), &ed_vk), (mldsa_id.as_slice(), &mldsa_vk)],
            )
            .expect("verify under scoped FastPq");
        assert_eq!(
            take_last_mldsa87_verify_provider(),
            Some(MlDsa87ProviderId::FastPq)
        );
    });
    assert_eq!(active_mldsa87_provider(), MlDsa87ProviderId::RustCrypto);
    assert_eq!(
        mldsa87_startup_status().serving,
        MlDsa87ProviderId::RustCrypto
    );
    assert!(!fastpq_kat_has_run());
}
