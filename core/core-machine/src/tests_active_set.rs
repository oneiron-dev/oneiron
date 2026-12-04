//! Machine's folded key records as a seal asks them (`core_secret::ActiveKeyRecords`; the encryption switch's
//! rule R3: "a sender takes the active record, never the newest; a staged key is never chosen").

use crate::tests::{PLAIN, World, word};
use crate::tests_key_records::{THIRD_PART, stated};
use crate::acts::*;
use crate::*;
use core_people::ActDraft;
use core_base::fingerprint::Purpose;
use core_grant::Reach;
use core_secret::{ActiveKeyRecords, CapsuleContext, Keystore, PolicyRead, Protects};

const PURPOSE_SEALED_HERE: Purpose = Purpose::new("machine.sealed_in_a_test");

/// Secret's real seal, handed Machine's part as the state of key records: the registration names the two active
/// records of the machine's receiving key, in the list's order, and never the staged record of a third algorithm.
/// Once an Owner made a successor of one part active, the old receiving key is sealed to no more: the active set
/// no longer states its bytes, and the seal refuses before anything is sealed. A removed machine answers nothing.
#[test]
fn a_seal_takes_the_active_records_and_never_a_staged_or_a_replaced_one() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let me = Recipient::machine(laptop);
    let key = Keystore::in_memory().receiving_key().unwrap();
    let said = w.sign_next(&laptop_key, crate::pairing::receiving_key_draft(laptop, key.clone()));
    w.fold(&said, PLAIN).unwrap();
    let third = KeyStated { purpose: PURPOSE_RECEIVES_SEALED, ..stated(&w, me, THIRD_PART, 1, b"the key of a third part, staged") };
    let stage = w.sign_next(&laptop_key, key_record_draft(&third));
    w.fold(&stage, PLAIN).unwrap();
    assert_eq!(w.part.key_record(&third.id()).map(|record| record.state), Some(KeyRecordState::Staged));

    let receives = PURPOSE_RECEIVES_SEALED;
    let seal = |part: &MachinePart| {
        let records = CapsuleContext { key_records: Some(part), expected_slot: Some((laptop.0, receives.as_str())), ..CapsuleContext::between_machines(Protects::Payload) };
        core_secret::seal_for(&PolicyRead::never_changed(), &records, &key, PURPOSE_SEALED_HERE, b"bound to this", b"plain").and_then(core_secret::Sealing::sealed).map(|sealed| sealed.into_parts().1)
    };
    let [(x25519, _), (ml_kem, _)] = key.parts();
    let active = |part: &MachinePart, algorithm| part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, algorithm).map(|record| record.id.0);
    let registration = seal(&w.part).expect("sealed to the active records");
    assert_eq!(registration.key_records, vec![active(&w.part, x25519).unwrap(), active(&w.part, ml_kem).unwrap()]);
    assert!(!registration.key_records.contains(&third.id().0), "a staged record is never chosen");
    assert_eq!(w.part.active_set(laptop.0, receives.as_str()).len(), 2);

    // A successor of the X25519 part with other bytes, made active by an Owner: the old key is sealed to no more.
    let other = Keystore::in_memory().receiving_key().unwrap();
    let successor = KeyStated { generation: 2, material: KeyMaterial::Bytes(other.parts()[0].1.clone()), ..w.part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, x25519).unwrap().stated };
    let publish = w.sign_next(&laptop_key, key_record_draft(&successor));
    w.fold(&publish, PLAIN).unwrap();
    let activate = w.sign_next(&owner, key_activation_draft(successor.id()));
    w.fold(&activate, PLAIN).unwrap();
    assert_eq!(word(seal(&w.part)), core_secret::words::KEY_RECORDS_NOT_ONE_ACTIVE_SET);

    // A machine that is removed is answered nothing.
    let gone = w.sign_next(&owner, ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    w.fold(&gone, PLAIN).unwrap();
    assert!(w.part.active_set(laptop.0, receives.as_str()).is_empty());
}

/// The second reading of the join's first run (MED 2): a rotated machine is still handed its capsule. The key a
/// sender seals to is made of the ACTIVE record of each part, so after an Owner made generation 2 of one part
/// active the seal goes to that part's new bytes and to the other part's standing ones, and the registration names
/// exactly those two records. Before any rotation it is the key the machine stated. The doors: a machine that
/// stated no key and a machine that was removed are sealed nothing, each with the true word.
#[test]
fn a_rotated_machine_is_sealed_to_the_key_of_its_active_generation() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let me = Recipient::machine(laptop);
    assert_eq!(word(w.part.active_receiving_key(&laptop)), words::NO_RECEIVING_KEY, "no key stated: nothing is sealed for it");
    let key = Keystore::in_memory().receiving_key().unwrap();
    let said = w.sign_next(&laptop_key, crate::pairing::receiving_key_draft(laptop, key.clone()));
    w.fold(&said, PLAIN).unwrap();
    assert_eq!(w.part.active_receiving_key(&laptop).unwrap(), key, "generation 1 of both parts: the key the machine stated");

    let [(x25519, _), (ml_kem, standing_ml_kem)] = key.parts();
    let other = Keystore::in_memory().receiving_key().unwrap();
    let successor = KeyStated { generation: 2, material: KeyMaterial::Bytes(other.parts()[0].1.clone()), ..w.part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, x25519).unwrap().stated };
    let publish = w.sign_next(&laptop_key, key_record_draft(&successor));
    w.fold(&publish, PLAIN).unwrap();
    assert_eq!(w.part.active_receiving_key(&laptop).unwrap(), key, "a staged successor is never sealed to");
    let activate = w.sign_next(&owner, key_activation_draft(successor.id()));
    w.fold(&activate, PLAIN).unwrap();

    assert_eq!(word(w.part.receiving_key_or_refusal(&laptop).cloned()), words::RECEIVING_KEY_REPLACED, "the stated key is no longer the one sealed to");
    let rotated = w.part.active_receiving_key(&laptop).expect("the key of the active generation of each part");
    assert_eq!(rotated.parts(), [(x25519, other.parts()[0].1.clone()), (ml_kem, standing_ml_kem)]);
    let receives = PURPOSE_RECEIVES_SEALED;
    let records = CapsuleContext { key_records: Some(&w.part), expected_slot: Some((laptop.0, receives.as_str())), ..CapsuleContext::between_machines(Protects::Payload) };
    let registration = core_secret::seal_for(&PolicyRead::never_changed(), &records, &rotated, PURPOSE_SEALED_HERE, b"bound to this", b"plain").and_then(core_secret::Sealing::sealed).map(|sealed| sealed.into_parts().1).expect("sealed for the rotated machine");
    let ml_kem_record = w.part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, ml_kem).unwrap().id.0;
    assert_eq!(registration.key_records, vec![successor.id().0, ml_kem_record], "the registration names the active generation of each part");

    let gone = w.sign_next(&owner, ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    w.fold(&gone, PLAIN).unwrap();
    assert_eq!(word(w.part.active_receiving_key(&laptop)), words::NO_RECEIVING_KEY, "a removed machine is sealed nothing");
}
