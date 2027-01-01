use crate::tests::{World, word};
use crate::tests_key_records::{THIRD_PART, stated};
use crate::acts::*;
use crate::*;
use core_people::ActDraft;
use core_base::fingerprint::Purpose;
use core_secret::{ActiveKeyRecords, CapsuleContext, Keystore, PolicyRead, Protects};

const PURPOSE_SEALED_HERE: Purpose = Purpose::new("machine.sealed_in_a_test");

#[test]
fn sealing_follows_only_the_active_generation_of_each_record_until_removal() {
    for stage_third in [false, true] {
        let (mut w, laptop, signer) = World::paired();
        let recipient = Recipient::machine(laptop);
        let purpose = PURPOSE_RECEIVES_SEALED;
        let seal = |part: &MachinePart, key: &core_secret::ReceivingKey| {
            let context = CapsuleContext {
                key_records: Some(part),
                expected_slot: Some((laptop.0, purpose.as_str())),
                ..CapsuleContext::between_machines(Protects::Payload)
            };
            core_secret::seal_for(&PolicyRead::never_changed(), &context, key, PURPOSE_SEALED_HERE, b"bound to this", b"plain")
                .and_then(core_secret::Sealing::sealed)
                .map(|sealed| sealed.into_parts().1.key_records)
        };
        assert_eq!(word(w.part.active_receiving_key(&laptop)), words::NO_RECEIVING_KEY);
        let key = Keystore::in_memory().receiving_key().unwrap();
        w.submit(&signer, receiving_key_draft(laptop, key.clone())).unwrap();
        let [(x25519, _), (ml_kem, standing)] = key.parts();
        let first = w.part.active_key_record(&recipient, &purpose, x25519).unwrap();
        let second = w.part.active_key_record(&recipient, &purpose, ml_kem).unwrap();
        assert_eq!(w.part.active_receiving_key(&laptop).unwrap(), key);
        if stage_third {
            let third = KeyStated {
                purpose: purpose.clone(),
                ..stated(&w, recipient, THIRD_PART, 1, b"third part")
            };
            w.submit(&signer, key_record_draft(&third)).unwrap();
            assert_eq!(w.part.key_record(&third.id()).unwrap().state, KeyRecordState::Staged);
        }
        assert_eq!(seal(&w.part, &key).unwrap(), [first.id.0, second.id.0]);
        assert_eq!(w.part.active_set(laptop.0, purpose.as_str()).len(), 2);

        let [(algorithm, bytes), _] = Keystore::in_memory().receiving_key().unwrap().parts();
        assert_eq!(algorithm, x25519);
        let successor = KeyStated {
            generation: 2,
            material: KeyMaterial::Bytes(bytes.clone()),
            ..first.stated
        };
        w.submit(&signer, key_record_draft(&successor)).unwrap();
        assert_eq!(w.part.active_receiving_key(&laptop).unwrap(), key);
        w.approve(key_activation_draft(successor.id()));
        assert_eq!(word(seal(&w.part, &key)), core_secret::words::KEY_RECORDS_NOT_ONE_ACTIVE_SET);
        assert_eq!(word(w.part.receiving_key_or_refusal(&laptop).cloned()), words::RECEIVING_KEY_REPLACED);
        let rotated = w.part.active_receiving_key(&laptop).unwrap();
        assert_eq!(rotated.parts(), [(x25519, bytes), (ml_kem, standing)]);
        assert_eq!(seal(&w.part, &rotated).unwrap(), [successor.id().0, second.id.0]);

        let remove = Removal { machine: laptop, reason: RemovalReason::ByOwner };
        w.approve(ActDraft::of(KIND_REMOVED, &remove));
        assert!(w.part.active_set(laptop.0, purpose.as_str()).is_empty());
        assert_eq!(word(w.part.active_receiving_key(&laptop)), words::NO_RECEIVING_KEY);
    }
}
