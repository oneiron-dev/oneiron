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
