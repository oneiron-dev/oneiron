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
