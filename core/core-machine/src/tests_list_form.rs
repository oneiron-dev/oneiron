//! Machine's folded key records as the OPEN of a capsule in the list form asks them (`core_secret::KeyRecordsToOpen`;
//! the encryption switch, version 2, design part 3: each part carries the reference to the recipient's signed key
//! record of its algorithm). Secret's real seal and real open, on Machine's real part: no stand-in.

use crate::tests::{PLAIN, World};
use crate::tests_key_records::stated;
use crate::*;
use core_base::fingerprint::Purpose;
use core_grant::Reach;
use core_secret::policy::{Policy, PolicyStanding, Span};
use core_secret::{AlgorithmId, CapsuleClass, CapsuleContext, Keystore, KeyRecordsToOpen, NamedRecord, OpenContext, PolicyRead, Protects};

const PURPOSE_SEALED_HERE: Purpose = Purpose::new("machine.sealed_in_a_list_test");
const TRIPLE: [AlgorithmId; 3] = [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024, AlgorithmId::HQC_5];

/// A machine whose receiving key gives the two records of generation 1, and which stages and an Owner activates a
/// record of a third algorithm, whose key its own keystore made: under a revision that writes the three parts,
/// Secret seals in the list form to the three ACTIVE records (while the third is staged the seal waits), and the
/// machine opens by the references its capsule carries. By reference, Machine answers the active record with its bytes, a staged record as opening nothing,
/// and a reference no record of the recipient has, or another recipient's, as not the recipient's.
#[test]
fn a_list_form_capsule_sealed_to_the_active_records_opens_by_the_references_it_carries() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let (other, _, _) = w.pair(2, Reach::Vault, None, None);
    let receives = PURPOSE_RECEIVES_SEALED;
    let me = Recipient::machine(laptop);
    let mut keystore = Keystore::in_memory();
    let key = keystore.receiving_key().unwrap();
    let said = w.sign_next(&laptop_key, crate::pairing::receiving_key_draft(laptop, key.clone()));
    w.fold(&said, PLAIN).unwrap();
    let mut draw = |bytes: &mut [u8]| {
        bytes.copy_from_slice(&Keystore::random(bytes.len()));
        Ok(())
    };
    let (_, hqc) = keystore.make_part_key(AlgorithmId::HQC_5, &mut draw).unwrap();
    let third = KeyStated { purpose: PURPOSE_RECEIVES_SEALED, ..stated(&w, me, AlgorithmId::HQC_5, 1, &hqc) };
    let stage = w.sign_next(&laptop_key, key_record_draft(&third));
    w.fold(&stage, PLAIN).unwrap();

    let mut moved = Policy::default_of_the_build().next_revision();
    for class in &mut moved.classes {
        class.written = TRIPLE.to_vec();
        class.read = vec![Span { list: TRIPLE[..2].to_vec(), from: 1, to: 1 }, Span { list: TRIPLE.to_vec(), from: 2, to: 2 }];
    }
    let policy = PolicyRead { value: moved.to_value(), standing: PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };
    let slot = (laptop.0, receives.as_str());
    let seal = |part: &MachinePart| {
        let context = CapsuleContext { key_records: Some(part), expected_slot: Some(slot), ..CapsuleContext::between_machines(Protects::Payload) };
        core_secret::seal_for(&policy, &context, &key, PURPOSE_SEALED_HERE, b"bound", b"plain").and_then(core_secret::Sealing::sealed).map(|sealed| sealed.into_parts())
    };
    // Staged: no active record of the third part, so the seal of the three waits and seals nothing.
    assert_eq!(seal(&w.part).unwrap_err().word, core_secret::words::SEAL_WAITS_FOR_POLICY);
    assert_eq!(w.part.record_named(laptop.0, core_secret::key_record_reference(&third.id().0)), NamedRecord::OpensNothing, "a staged record opens nothing");

    let activate = w.sign_next(&owner, key_activation_draft(third.id()));
    w.fold(&activate, PLAIN).unwrap();
    let (capsule, registration) = seal(&w.part).expect("sealed to the three active records");
    let active: Vec<_> = TRIPLE.iter().map(|algorithm| w.part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, *algorithm).unwrap().id.0).collect();
    assert_eq!(registration.key_records, active);
    let open = OpenContext { by_role: CapsuleClass::BetweenYourMachines, declared: None, key_records: &w.part, slot };
    assert_eq!(keystore.open_sealed_to_key_records(&policy, &open, PURPOSE_SEALED_HERE, b"bound", &capsule).unwrap(), b"plain");

    let answered = w.part.record_named(laptop.0, core_secret::key_record_reference(&third.id().0));
    assert!(matches!(answered, NamedRecord::Opens(record) if record.algorithm == AlgorithmId::HQC_5 && record.public == &hqc[..]), "{answered:?}");
    assert_eq!(w.part.record_named(laptop.0, [0x5a; 16]), NamedRecord::NotTheRecipients);
    assert_eq!(w.part.record_named(other.0, core_secret::key_record_reference(&third.id().0)), NamedRecord::NotTheRecipients, "another recipient's");
    let elsewhere = OpenContext { slot: (other.0, receives.as_str()), ..open };
    assert_eq!(keystore.open_sealed_to_key_records(&policy, &elsewhere, PURPOSE_SEALED_HERE, b"bound", &capsule).unwrap_err().word, core_secret::words::KEY_RECORD_NOT_THE_RECIPIENTS);
}
