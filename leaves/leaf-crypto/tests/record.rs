// COPIED FROM crates/oneiron-crypto/tests/record.rs @ fc850abbb26
//! Signature-record contract: a dual record with one of its two signatures stripped is
//! refused, and never passes on the signature that is left.

use leaf_crypto::{
    Error, SigPurpose, SignatureRecord, SigningKey, SuiteId, VerifyPolicy, VerifyingKey, sign,
};

const SIGNER: &[u8] = b"root-1";
const SUBJECT: &[u8] = b"release manifest v1: sha256 of artifacts";
const ED_ID: &[u8] = b"ed-1";
const SLH_ID: &[u8] = b"slh-1";
const DUAL: SuiteId = SuiteId::SIG_DUAL_ED25519_SLHDSA_SHA2_256S_V1;
const ED: SuiteId = SuiteId::SIG_ED25519_V1;

struct Keys {
    ed: SigningKey,
    slh: SigningKey,
    ed_vk: VerifyingKey,
    slh_vk: VerifyingKey,
}

fn keys() -> Keys {
    let ed = SigningKey::generate_ed25519(&mut getrandom::SysRng).expect("ed25519");
    let slh = SigningKey::generate_slhdsa_sha2_256s(&mut getrandom::SysRng).expect("slh-dsa");
    let (ed_vk, slh_vk) = (ed.verifying_key(), slh.verifying_key());
    Keys {
        ed,
        slh,
        ed_vk,
        slh_vk,
    }
}

fn policy(suite: SuiteId) -> VerifyPolicy<'static> {
    VerifyPolicy {
        suite,
        purpose: SigPurpose::ReleaseManifest,
        signer: SIGNER,
        min_epoch: 1,
    }
}

fn sign_with(keys: &Keys, suite: SuiteId) -> SignatureRecord {
    sign(
        suite,
        SigPurpose::ReleaseManifest,
        2,
        SIGNER,
        SUBJECT,
        &[(ED_ID, &keys.ed), (SLH_ID, &keys.slh)],
        &mut getrandom::SysRng,
    )
    .expect("sign")
}

fn verifying(keys: &Keys) -> [(&'static [u8], &VerifyingKey); 2] {
    [(ED_ID, &keys.ed_vk), (SLH_ID, &keys.slh_vk)]
}

/// Offset of the body tag: magic 4, version 2, suite 2, purpose 2, epoch 8, signer lp8.
fn body_at() -> usize {
    4 + 2 + 2 + 2 + 8 + 1 + SIGNER.len()
}

/// Length of one encoded entry: suite 2, key id lp8, length 4, signature.
fn entry_len(key_id: &[u8], sig_len: usize) -> usize {
    2 + 1 + key_id.len() + 4 + sig_len
}

#[test]
fn a_dual_record_with_one_signature_stripped_is_refused() {
    let keys = keys();
    let bytes = sign_with(&keys, DUAL).to_bytes();
    let count_at = body_at() + 1;
    let ed_entry = entry_len(ED_ID, 64);

    let mut no_slh = bytes[..count_at + 1 + ed_entry].to_vec();
    no_slh[count_at] = 1;
    assert_eq!(
        SignatureRecord::parse(&no_slh),
        Err(Error::SignatureMissing("sig-slhdsa-sha2-256s-v1"))
    );

    let mut no_ed = bytes[..count_at + 1].to_vec();
    no_ed.extend_from_slice(&bytes[count_at + 1 + ed_entry..]);
    no_ed[count_at] = 1;
    assert_eq!(
        SignatureRecord::parse(&no_ed),
        Err(Error::SignatureMissing("sig-ed25519-v1"))
    );

    // Relabelled to the single Ed25519 suite as well: it parses, but a verifier that
    // requires the dual policy refuses it, and the signature no longer verifies under
    // the single policy because the suite and roster are signed.
    let mut relabelled = no_slh.clone();
    relabelled[6..8].copy_from_slice(&ED.0.to_be_bytes());
    let record = SignatureRecord::parse(&relabelled).expect("structurally a single record");
    assert_eq!(
        record.verify(SUBJECT, &policy(DUAL), &verifying(&keys)),
        Err(Error::SuiteNotAccepted("sig-ed25519-v1"))
    );
    assert_eq!(
        record.verify(SUBJECT, &policy(ED), &verifying(&keys)),
        Err(Error::SignatureInvalid("sig-ed25519-v1"))
    );
}

/// One signature of a record, checked alone against the key it names, is refused over another subject.
#[test]
fn one_signature_checked_alone_is_refused_when_it_does_not_hold() {
    let key = SigningKey::generate_ed25519(&mut getrandom::SysRng).expect("ed25519");
    let record = sign(
        ED,
        SigPurpose::ReleaseManifest,
        2,
        SIGNER,
        SUBJECT,
        &[(ED_ID, &key)],
        &mut getrandom::SysRng,
    )
    .expect("sign");
    let checked =
        |subject: &[u8]| record.verify_one(subject, &policy(ED), ED_ID, &key.verifying_key());
    assert_eq!(checked(SUBJECT), Ok(()));
    assert_eq!(
        checked(b"another subject"),
        Err(Error::SignatureInvalid("sig-ed25519-v1"))
    );
}

/// Cross-provider record compatibility: a dual `Ed25519 + ML-DSA-87` (`0x0205`) receipt signed
/// under the first provider (`ml-dsa` 0.1.2) verifies under the second provider (`fastpq`), and
/// a receipt signed under the second provider verifies under the first.
#[test]
fn dual_mldsa87_record_signed_by_either_provider_verifies_under_the_other() {
    use leaf_crypto::{MlDsa87ProviderId, activate_mldsa87_provider};

    struct RestoreDefault;
    impl Drop for RestoreDefault {
        fn drop(&mut self) {
            let _ = activate_mldsa87_provider(MlDsa87ProviderId::DEFAULT);
        }
    }
    let _restore = RestoreDefault;

    let suite = SuiteId::SIG_DUAL_ED25519_MLDSA87_V1;
    let mldsa_id = b"mldsa-1";
    let ed_seed = [0x12u8; 32];
    let mldsa_seed = [0x34u8; 32];
    let receipt_policy = VerifyPolicy {
        suite,
        purpose: SigPurpose::Receipt,
        signer: SIGNER,
        min_epoch: 1,
    };

    // 1. Sign under the first provider (`ml-dsa` 0.1.2).
    let status_first = activate_mldsa87_provider(MlDsa87ProviderId::RustCrypto);
    assert_eq!(status_first.serving, MlDsa87ProviderId::RustCrypto);
    let ed = SigningKey::ed25519_from_seed(&ed_seed);
    let mldsa_first = SigningKey::mldsa87_from_seed(&mldsa_seed);
    let pk_first = mldsa_first.verifying_key().to_bytes();
    let rec_from_first = sign(
        suite,
        SigPurpose::Receipt,
        2,
        SIGNER,
        SUBJECT,
        &[(ED_ID, &ed), (mldsa_id, &mldsa_first)],
        &mut getrandom::SysRng,
    )
    .expect("sign first")
    .to_bytes();

    // 2. Switch to the second provider (`fastpq`): verify the first provider's record and sign a new one.
    let status_second = activate_mldsa87_provider(MlDsa87ProviderId::FastPq);
    assert_eq!(status_second.serving, MlDsa87ProviderId::FastPq);
    let mldsa_second = SigningKey::mldsa87_from_seed(&mldsa_seed);
    let pk_second = mldsa_second.verifying_key().to_bytes();
    assert_eq!(
        pk_first, pk_second,
        "same public key bytes from both providers"
    );
    let ed_vk = ed.verifying_key();
    let mldsa_vk = VerifyingKey::from_bytes(SuiteId::SIG_MLDSA87_V1, &pk_first).expect("vk");
    let verifying = [(ED_ID, &ed_vk), (mldsa_id.as_slice(), &mldsa_vk)];
    SignatureRecord::parse(&rec_from_first)
        .expect("parse first")
        .verify(SUBJECT, &receipt_policy, &verifying)
        .expect("second provider verifies first provider record");

    let rec_from_second = sign(
        suite,
        SigPurpose::Receipt,
        2,
        SIGNER,
        SUBJECT,
        &[(ED_ID, &ed), (mldsa_id, &mldsa_second)],
        &mut getrandom::SysRng,
    )
    .expect("sign second")
    .to_bytes();

    // 3. Switch back to the first provider (`ml-dsa` 0.1.2): verify the second provider's record.
    activate_mldsa87_provider(MlDsa87ProviderId::RustCrypto);
    SignatureRecord::parse(&rec_from_second)
        .expect("parse second")
        .verify(SUBJECT, &receipt_policy, &verifying)
        .expect("first provider verifies second provider record");

    // Tampering with the ML-DSA-87 signature is rejected by both providers.
    let mut tampered = rec_from_second.clone();
    *tampered.last_mut().expect("non-empty") ^= 1;
    let parsed_tampered = SignatureRecord::parse(&tampered).expect("parses");
    assert_eq!(
        parsed_tampered.verify(SUBJECT, &receipt_policy, &verifying),
        Err(Error::SignatureInvalid("sig-mldsa87-v1"))
    );
    activate_mldsa87_provider(MlDsa87ProviderId::FastPq);
    assert_eq!(
        parsed_tampered.verify(SUBJECT, &receipt_policy, &verifying),
        Err(Error::SignatureInvalid("sig-mldsa87-v1"))
    );
}
