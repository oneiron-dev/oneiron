use crate::key_succession::{
    CompromiseRevocation, DeviceCert, KeySuccessionChain as Chain, KeySuccessionLink as Link,
    MAX_SUCCESSION_HOPS,
    SuccessionError::{self, *},
    VerifyKey, WitnessAttestation, device_cert_signing_bytes, link_signing_bytes,
    pop_signing_bytes, witness_signing_bytes,
};
use proptest::prelude::*;

const VAULT: [u8; 32] = [0xAA; 32];

fn key(epoch: u64) -> Vec<u8> {
    format!("vault-key-epoch-{epoch}").into_bytes()
}

fn test_key_sig(public_key: &[u8], message: &[u8]) -> Vec<u8> {
    let mut h = core_pack_api::base::fingerprint::FileHasher::new();
    h.update(b"test-vault-sig:");
    h.update(&(public_key.len() as u64).to_le_bytes());
    h.update(public_key);
    h.update(message);
    h.finish().to_vec()
}

fn test_witness_sig(witness_id: &[u8; 32], message: &[u8]) -> Vec<u8> {
    let mut h = core_pack_api::base::fingerprint::FileHasher::new();
    h.update(b"test-witness-sig:");
    h.update(witness_id);
    h.update(message);
    h.finish().to_vec()
}

fn verify_test_signature(subject: VerifyKey<'_>, message: &[u8], sig: &[u8]) -> bool {
    match subject {
        VerifyKey::VaultKey(pk) => test_key_sig(pk, message) == sig,
        VerifyKey::Witness(wid) => test_witness_sig(wid, message) == sig,
    }
}

fn owner_signed(mut link: Link) -> Link {
    let msg = link_signing_bytes(&link).unwrap();
    link.old_key_sig = Some(test_key_sig(&link.from_public_key, &msg));
    link
}

fn rotation(from_epoch: u64, to_epoch: u64, effective_at_ms: u64, grace_until_ms: u64) -> Link {
    let mut link = Link {
        vault_id: VAULT,
        from_epoch,
        to_epoch,
        from_public_key: key(from_epoch),
        to_public_key: key(to_epoch),
        effective_at_ms,
        grace_until_ms,
        old_key_sig: None,
        new_key_pop_sig: vec![],
        revocation: None,
    };
    let msg = pop_signing_bytes(&link).unwrap();
    link.new_key_pop_sig = test_key_sig(&link.to_public_key, &msg);
    owner_signed(link)
}

fn compromised(epoch: u64, at: u64, grace: u64, required_quorum: u16, count: usize) -> Link {
    let mut link = rotation(epoch, epoch + 1, at, grace);
    link.old_key_sig = None;
    link.revocation = Some(CompromiseRevocation {
        reason: "device stolen".into(),
        required_quorum,
        witness_attestations: vec![],
    });
    link.new_key_pop_sig = test_key_sig(&link.to_public_key, &pop_signing_bytes(&link).unwrap());
    let witnesses = (1..=count)
        .map(|i| {
            let witness_id = [i as u8; 32];
            let message = witness_signing_bytes(&link, &witness_id).unwrap();
            WitnessAttestation {
                witness_id,
                signature: test_witness_sig(&witness_id, &message),
            }
        })
        .collect();
    link.revocation.as_mut().unwrap().witness_attestations = witnesses;
    link
}

fn verify(policy: u16, links: &[Link]) -> Result<Chain, SuccessionError> {
    Chain::verify(VAULT, 1, key(1), policy, links, verify_test_signature)
}

proptest! {
    #[test]
    fn key_succession_compromise_forces_zero_grace_across_timestamps(
        effective_at_ms in 1u64..100_000,
        claimed_grace_until_ms in 0u64..200_000,
        query_ms in 0u64..200_000,
    ) {
        let link = compromised(1, effective_at_ms, claimed_grace_until_ms, 1, 1);
        let chain = verify(1, &[link]).unwrap();
        let old = chain.epoch_record(1).unwrap().superseded.unwrap();
        prop_assert!(old.compromised);
        prop_assert_eq!(old.grace_until_ms, effective_at_ms);
        let k = key(1);
        for at in [effective_at_ms - 1, effective_at_ms, query_ms] {
            let expected = if at < effective_at_ms {
                Ok(k.as_slice())
            } else {
                Err(KeyRevoked)
            };
            prop_assert_eq!(chain.verify_historical_delivery_key(1, at), expected);
        }
    }

    #[test]
    fn key_succession_witness_quorum_enforces_policy_floor_and_transcript_binding(
        policy_min in 0u16..=5,
        wire_required in 0u16..=5,
        signed_quorum in 1u16..=5,
        valid_count in 0usize..=5,
    ) {
        let mut link = compromised(1, 1000, 5000, signed_quorum, valid_count);
        link.revocation.as_mut().unwrap().required_quorum = wire_required;
        let result = verify(policy_min, &[link]);
        if policy_min > 0
            && wire_required >= policy_min
            && wire_required == signed_quorum
            && valid_count >= usize::from(wire_required)
        {
            prop_assert!(result.is_ok());
        } else {
            prop_assert_eq!(result, Err(InsufficientWitnessQuorum));
        }
    }
}

#[test]
fn rotations_limit_grace_to_inbound_deliveries_and_require_contiguous_epochs() {
    let link = rotation(1, 2, 1000, 5000);
    let mut missing = link.clone();
    missing.old_key_sig = None;
    let mut bad_pop = link.clone();
    bad_pop.new_key_pop_sig[0] ^= 0xff;
    for (invalid, err) in [
        (rotation(1, 3, 1000, 5000), NonContiguousEpoch),
        (missing, MissingOldKeySignature),
        (bad_pop, InvalidNewKeyPopSignature),
        (rotation(1, 2, 5000, 4999), InvalidGraceWindow),
    ] {
        assert_eq!(verify(2, &[invalid]), Err(err));
    }
    let chain = verify(2, &[link]).unwrap();
    assert_eq!(chain.latest_epoch(), 2);
    assert_eq!(chain.latest_public_key(), key(2));
    assert!(!chain.can_sign_outbound(1) && chain.can_sign_outbound(2));
    for at in [1000, 3000, 5000] {
        assert_eq!(
            chain.verify_inbound_delivery_key(1, at),
            Ok(key(1).as_slice())
        );
    }
    assert_eq!(
        chain.verify_inbound_delivery_key(1, 5001),
        Err(GraceExpired)
    );
}

#[test]
fn key_succession_enforces_zero_grace_compromise_revocation_and_device_cert() {
    let mut chain = verify(2, &[rotation(1, 2, 1000, 5000)]).unwrap();
    let link = compromised(2, 4000, 99000, 2, 2);
    let mut duplicate = link.clone();
    let witnesses = &mut duplicate.revocation.as_mut().unwrap().witness_attestations;
    witnesses[1] = witnesses[0].clone();
    let mut invalid = link.clone();
    invalid.revocation.as_mut().unwrap().witness_attestations[1].signature[0] ^= 0xff;
    for (bad, error) in [
        (compromised(2, 4000, 99000, 2, 1), InsufficientWitnessQuorum),
        (duplicate, DuplicateWitness),
        (invalid, InsufficientWitnessQuorum),
    ] {
        assert_eq!(chain.append_link(&bad, verify_test_signature), Err(error));
        assert_eq!(chain.latest_epoch(), 2);
    }
    assert_eq!(link.effective_grace_until_ms(), 4000);
    chain.append_link(&link, verify_test_signature).unwrap();
    let old = chain.epoch_record(2).unwrap().superseded.unwrap();
    assert!(old.compromised);
    assert_eq!(old.grace_until_ms, 4000);
    for at in [4000, 4001] {
        assert_eq!(chain.verify_inbound_delivery_key(2, at), Err(KeyRevoked));
        assert_eq!(chain.verify_historical_delivery_key(2, at), Err(KeyRevoked));
    }
    assert_eq!(
        chain.verify_historical_delivery_key(2, 3999),
        Ok(key(2).as_slice())
    );
    let mut reuse = rotation(3, 4, 4500, 6000);
    reuse.to_public_key = key(2);
    reuse.new_key_pop_sig = test_key_sig(&key(2), &pop_signing_bytes(&reuse).unwrap());
    assert_eq!(
        chain.append_link(&owner_signed(reuse), verify_test_signature),
        Err(KeyUnchangedOrReused)
    );

    let cert = |key_epoch, endpoint, valid_from_ms, valid_until_ms| {
        let mut c = DeviceCert {
            vault_id: VAULT,
            key_epoch,
            endpoint_id: [endpoint; 32],
            valid_from_ms,
            valid_until_ms,
            signature: vec![],
        };
        c.signature = test_key_sig(&key(key_epoch), &device_cert_signing_bytes(&c).unwrap());
        c
    };
    let check = |c: &DeviceCert, at| chain.verify_device_cert(c, at, verify_test_signature);
    let revoked = cert(2, 1, 1500, 10000);
    assert_eq!(check(&revoked, 3999), Ok(()));
    assert_eq!(check(&revoked, 4000), Err(KeyRevoked));
    let mut current = cert(3, 2, 4000, 8000);
    for at in [4000, 8000] {
        assert_eq!(check(&current, at), Ok(()));
    }
    for at in [3999, 8001] {
        assert_eq!(check(&current, at), Err(CertOutsideValidityWindow));
    }
    current.signature[0] ^= 0xff;
    assert_eq!(check(&current, 5000), Err(InvalidDeviceCertSignature));
    let next = cert(3, 3, 5000, 12000);
    assert_eq!(check(&next, 6000), Ok(()));
    assert_eq!(chain.vault_id(), VAULT);
}

#[test]
fn succession_hop_limit_applies_to_append_and_full_verification() {
    let mut links: Vec<_> = (0..16)
        .map(|n| {
            let at = (n + 1) * 1000;
            rotation(n, n + 1, at, at + 500)
        })
        .collect();
    let check = |links: &[Link]| Chain::verify(VAULT, 0, key(0), 2, links, verify_test_signature);
    let mut chain = check(&links).unwrap();
    assert_eq!(chain.hops(), MAX_SUCCESSION_HOPS);
    let extra = rotation(16, 17, 20000, 21000);
    assert_eq!(
        chain.append_link(&extra, verify_test_signature),
        Err(MaxHopsExceeded)
    );
    links.push(extra);
    assert_eq!(check(&links), Err(MaxHopsExceeded));
}

#[test]
fn key_succession_rejects_wire_quorum_downgrade_below_verifier_policy() {
    let signed = |required, count| compromised(1, 2000, 9000, required, count);
    for (policy, rejected, accepted) in [
        (2, [signed(1, 1), signed(3, 2)], signed(2, 2)),
        (
            0,
            [signed(1, 1), owner_signed(signed(2, 1))],
            owner_signed(signed(0, 0)),
        ),
    ] {
        let mut chain = Chain::new_genesis(VAULT, 1, key(1), policy).unwrap();
        assert_eq!(chain.min_witness_quorum(), policy);
        for bad in rejected {
            assert_eq!(
                chain.append_link(&bad, verify_test_signature),
                Err(InsufficientWitnessQuorum)
            );
        }
        chain.append_link(&accepted, verify_test_signature).unwrap();
        assert_eq!(chain.latest_epoch(), 2);
        assert_eq!(chain.verify_inbound_delivery_key(1, 2000), Err(KeyRevoked));
    }
}

#[test]
fn key_succession_rejects_in_transit_required_quorum_tampering() {
    let transcript = |link: &Link| witness_signing_bytes(link, &[1; 32]);
    assert_eq!(
        transcript(&rotation(1, 2, 1000, 5000)),
        Err(EmptyRevocationReason)
    );
    let mut blank = compromised(1, 1000, 5000, 1, 0);
    blank.revocation.as_mut().unwrap().reason = "  ".into();
    assert_eq!(transcript(&blank), Err(EmptyRevocationReason));
    assert_eq!(
        transcript(&compromised(1, 1000, 5000, 0, 0)),
        Err(InsufficientWitnessQuorum)
    );

    let mut chain = Chain::new_genesis(VAULT, 1, key(1), 1).unwrap();
    let owner = owner_signed(compromised(1, 1000, 5000, 2, 2));
    for (mut link, quorum, error) in [
        (
            compromised(1, 1000, 5000, 2, 1),
            1,
            InsufficientWitnessQuorum,
        ),
        (owner.clone(), 1, InvalidOldKeySignature),
        (owner.clone(), 0, InvalidOldKeySignature),
    ] {
        link.revocation.as_mut().unwrap().required_quorum = quorum;
        assert_eq!(chain.append_link(&link, verify_test_signature), Err(error));
    }
    chain.append_link(&owner, verify_test_signature).unwrap();
    assert_eq!(chain.latest_epoch(), 2);
}
