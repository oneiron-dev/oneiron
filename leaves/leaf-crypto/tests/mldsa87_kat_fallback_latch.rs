//! This test needs its own process. No provider lookup may run before the
//! injected failure, including startup status checks in another test.

use leaf_crypto::{
    MLDSA87_FIRST_PROVIDER_TARGET,
    MlDsa87ProviderId::{FastPq, RustCrypto},
    SigPurpose, SignatureRecord, SigningKey, SuiteId, VerifyPolicy, VerifyingKey,
    activate_mldsa87_provider_with_kat, active_mldsa87_provider, fastpq_kat_has_run,
    mldsa87_startup_status, rustcrypto_kat_has_run, sign, take_last_mldsa87_sign_provider,
    take_last_mldsa87_verify_provider, with_mldsa87_provider,
};

#[test]
fn injected_fastpq_kat_failure_before_startup_latches_rustcrypto() {
    assert!(!fastpq_kat_has_run());
    assert!(!rustcrypto_kat_has_run());
    let failed = activate_mldsa87_provider_with_kat(FastPq, |id| {
        assert_eq!(id, FastPq);
        Err("injected".into())
    });
    assert_eq!(failed.requested, FastPq);
    assert_eq!(failed.serving, RustCrypto);
    assert_eq!(failed.target, MLDSA87_FIRST_PROVIDER_TARGET);
    assert!(
        failed
            .fallback_reason
            .as_deref()
            .expect("reason")
            .contains("injected")
    );
    assert!(rustcrypto_kat_has_run());
    assert!(!fastpq_kat_has_run());

    let latched = || {
        assert_eq!(active_mldsa87_provider(), RustCrypto);
        assert_eq!(mldsa87_startup_status(), &failed);
        assert_eq!(active_mldsa87_provider(), RustCrypto);
        assert!(!fastpq_kat_has_run());
    };
    latched();

    let policy = VerifyPolicy {
        suite: SuiteId::SIG_DUAL_ED25519_MLDSA87_V1,
        purpose: SigPurpose::Receipt,
        signer: b"latch-signer",
        min_epoch: 1,
    };
    let subject = b"latch-subject";
    let (ed_id, ml_id) = (b"ed-1".as_slice(), b"mldsa-1".as_slice());
    let ed = SigningKey::ed25519_from_seed(&[0x11; 32]);
    let mldsa = SigningKey::mldsa87_from_seed(&[0x22; 32]);
    assert_eq!(mldsa.mldsa87_provider(), Some(RustCrypto));

    let _ = take_last_mldsa87_sign_provider();
    let record = sign(
        policy.suite,
        policy.purpose,
        1,
        policy.signer,
        subject,
        &[(ed_id, &ed), (ml_id, &mldsa)],
        &mut getrandom::SysRng,
    )
    .expect("sign");
    assert_eq!(take_last_mldsa87_sign_provider(), Some(RustCrypto));

    let public = mldsa.verifying_key().to_bytes();
    let vk = VerifyingKey::from_bytes(SuiteId::SIG_MLDSA87_V1, &public).expect("vk");
    let keys = [(ed_id, &ed.verifying_key()), (ml_id, &vk)];
    let parsed = SignatureRecord::parse(&record.to_bytes()).expect("parse");
    let verify = |provider| {
        assert_eq!(active_mldsa87_provider(), provider);
        let _ = take_last_mldsa87_verify_provider();
        parsed.verify(subject, &policy, &keys).expect("verify");
        assert_eq!(take_last_mldsa87_verify_provider(), Some(provider));
    };
    verify(RustCrypto);
    with_mldsa87_provider(FastPq, || verify(FastPq));
    latched();
}
