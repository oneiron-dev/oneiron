use getrandom::SysRng;
use leaf_crypto::{
    CheckpointRef, Error, SigPurpose, SignatureRecord, SigningKey, SuiteId, VerifyPolicy,
    VerifyingKey, sign,
};

const ED_ID: &[u8] = b"ed-1";
const SUBJECT: &[u8] = b"release manifest v1: sha256 of artifacts";
const SINGLE: VerifyPolicy<'static> = VerifyPolicy {
    suite: SuiteId::SIG_ED25519_V1,
    purpose: SigPurpose::ReleaseManifest,
    signer: b"root-1",
    min_epoch: 1,
};

fn signed(policy: VerifyPolicy<'_>, keys: &[(&[u8], &SigningKey)]) -> SignatureRecord {
    sign(
        policy.suite,
        policy.purpose,
        2,
        policy.signer,
        SUBJECT,
        keys,
        &mut SysRng,
    )
    .expect("sign")
}

#[test]
fn a_dual_record_with_one_signature_stripped_is_refused() {
    let dual = VerifyPolicy {
        suite: SuiteId::SIG_DUAL_ED25519_SLHDSA_SHA2_256S_V1,
        ..SINGLE
    };
    let ed = SigningKey::generate_ed25519(&mut SysRng).expect("ed25519");
    let slh = SigningKey::generate_slhdsa_sha2_256s(&mut SysRng).expect("slh-dsa");
    let slh_id = b"slh-1".as_slice();
    let bytes = signed(dual, &[(ED_ID, &ed), (slh_id, &slh)]).to_bytes();

    // ONSG v1 header, lp8 signer and body tag, then count and two entries.
    let count = 4 + 2 + 2 + 2 + 8 + 1 + dual.signer.len() + 1;
    let end_ed = count + 1 + 2 + 1 + ED_ID.len() + 4 + 64;
    let mut no_slh = bytes[..end_ed].to_vec();
    no_slh[count] = 1;
    let mut no_ed = bytes[..=count].to_vec();
    no_ed.extend_from_slice(&bytes[end_ed..]);
    no_ed[count] = 1;
    for (stripped, missing) in [
        (&no_slh, "sig-slhdsa-sha2-256s-v1"),
        (&no_ed, "sig-ed25519-v1"),
    ] {
        assert_eq!(
            SignatureRecord::parse(stripped),
            Err(Error::SignatureMissing(missing))
        );
    }

    // The suite and roster are signed. Relabelling makes a parseable single
    // record, which must still fail both verification policies.
    no_slh[6..8].copy_from_slice(&SINGLE.suite.0.to_be_bytes());
    let record = SignatureRecord::parse(&no_slh).expect("structurally a single record");
    let verifying = [(ED_ID, &ed.verifying_key()), (slh_id, &slh.verifying_key())];
    assert_eq!(
        record.verify(SUBJECT, &dual, &verifying),
        Err(Error::SuiteNotAccepted("sig-ed25519-v1"))
    );
    assert_eq!(
        record.verify(SUBJECT, &SINGLE, &verifying),
        Err(Error::SignatureInvalid("sig-ed25519-v1"))
    );
}

#[test]
fn one_signature_checked_alone_is_refused_when_it_does_not_hold() {
    let key = SigningKey::generate_ed25519(&mut SysRng).expect("ed25519");
    let record = signed(SINGLE, &[(ED_ID, &key)]);
    let checked = |subject: &[u8]| record.verify_one(subject, &SINGLE, ED_ID, &key.verifying_key());
    assert_eq!(checked(SUBJECT), Ok(()));
    assert_eq!(
        checked(b"another subject"),
        Err(Error::SignatureInvalid("sig-ed25519-v1"))
    );
}

#[test]
fn dual_mldsa87_record_signed_by_either_provider_verifies_under_the_other() {
    use leaf_crypto::{
        MlDsa87ProviderId,
        MlDsa87ProviderId::{FastPq, RustCrypto},
        activate_mldsa87_provider,
    };

    struct RestoreDefault;
    impl Drop for RestoreDefault {
        fn drop(&mut self) {
            activate_mldsa87_provider(MlDsa87ProviderId::DEFAULT);
        }
    }
    let _restore = RestoreDefault;

    let policy = VerifyPolicy {
        suite: SuiteId::SIG_DUAL_ED25519_MLDSA87_V1,
        purpose: SigPurpose::Receipt,
        ..SINGLE
    };
    let id = b"mldsa-1".as_slice();
    let activate = |id| assert_eq!(activate_mldsa87_provider(id).serving, id);
    activate(RustCrypto);
    let ed = SigningKey::ed25519_from_seed(&[0x12; 32]);
    let receipt = |key: &SigningKey| signed(policy, &[(ED_ID, &ed), (id, key)]).to_bytes();
    let first = SigningKey::mldsa87_from_seed(&[0x34; 32]);
    let public = first.verifying_key().to_bytes();
    let from_first = receipt(&first);

    activate(FastPq);
    let second = SigningKey::mldsa87_from_seed(&[0x34; 32]);
    assert_eq!(second.verifying_key().to_bytes(), public);
    let vk = VerifyingKey::from_bytes(SuiteId::SIG_MLDSA87_V1, &public).expect("vk");
    let verifying = [(ED_ID, &ed.verifying_key()), (id, &vk)];
    let verify = |bytes: &[u8]| {
        SignatureRecord::parse(bytes)
            .expect("parse")
            .verify(SUBJECT, &policy, &verifying)
    };
    verify(&from_first).expect("FastPq verifies RustCrypto");
    let mut from_second = receipt(&second);

    activate(RustCrypto);
    verify(&from_second).expect("RustCrypto verifies FastPq");
    *from_second.last_mut().expect("signature") ^= 1;
    let refusal = Err(Error::SignatureInvalid("sig-mldsa87-v1"));
    assert_eq!(verify(&from_second), refusal);
    activate(FastPq);
    assert_eq!(verify(&from_second), refusal);
}

#[test]
fn a_cut_or_changed_signature_record_never_panics_and_stays_canonical() {
    let key = SigningKey::generate_ed25519(&mut SysRng).expect("ed25519");
    let mut bytes = sign(
        SINGLE.suite,
        SigPurpose::BatchCheckpoint,
        1,
        b"signer",
        b"subject",
        &[(b"e", &key)],
        &mut SysRng,
    )
    .expect("sign")
    .to_bytes();
    assert_eq!(
        SignatureRecord::parse(&bytes).expect("parse").to_bytes(),
        bytes
    );
    for at in 0..bytes.len() {
        assert!(SignatureRecord::parse(&bytes[..at]).is_err(), "cut at {at}");
        for bit in 0..8 {
            bytes[at] ^= 1 << bit;
            if let Ok(read) = SignatureRecord::parse(&bytes) {
                assert_eq!(read.to_bytes(), bytes);
            }
            bytes[at] ^= 1 << bit;
        }
    }
}

#[test]
fn a_checkpoint_reference_is_bounded_and_never_verifies_in_v1() {
    let checkpoint = |leaf_index| {
        let proof = CheckpointRef {
            checkpoint_epoch: 3,
            tree_size: 2,
            leaf_index,
            root: [7; 32],
            proof: vec![[4; 32]],
        };
        SignatureRecord::checkpoint_ref(SINGLE.suite, SINGLE.purpose, 2, SINGLE.signer, proof)
    };
    let record = checkpoint(1).expect("last leaf");
    let bytes = record.to_bytes();
    let parsed = SignatureRecord::parse(&bytes).expect("checkpoint");
    assert_eq!(parsed, record);
    assert_eq!(parsed.to_bytes(), bytes);
    assert_eq!(
        parsed.verify(SUBJECT, &SINGLE, &[]),
        Err(Error::CheckpointRefUnverified)
    );
    assert_eq!(
        checkpoint(2),
        Err(Error::CheckpointIndexOutOfRange {
            tree_size: 2,
            leaf_index: 2
        })
    );
}
