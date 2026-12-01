//! The promises of the inventory's registration half (the encryption switch's piece 7): every seal to a public
//! key leaves its registration, an alias of a key is found under that key, a registration holds no byte of a key
//! or of the plain, and a capsule made before the inventory is read as such and opens as it did.

use super::*;
use crate::envelope::{Sealing, seal_for, seal_for_machine};
use crate::policy::{PolicyRead, WaitsFor};
use crate::world_key::{WorldKey, WorldKeyBinding, WorldKeyPad, seal_world_key};
use crate::{Keystore, SecretValue};
use core_rows::form;
use std::collections::BTreeSet;

const HAND_OVER: Purpose = Purpose::new("test.inventory.hand_over");
const ELSEWHERE: Purpose = Purpose::new("test.inventory.elsewhere");

fn id(text: &str) -> Id {
    Id::of(HAND_OVER, &[text.as_bytes()])
}

fn binding_of(key: &WorldKey) -> WorldKeyBinding {
    WorldKeyBinding { vault: id("vault"), world: id("world"), generation: 1, owner: id("owner"), policy_revision: id("revision"), commitment: key.commitment() }
}

fn made(sealing: Result<Sealing, Refusal>) -> (Envelope, Registration) {
    sealing.unwrap().sealed().unwrap().into_parts()
}

/// A wrap of `key` under the purpose `ELSEWHERE`: the same key in another wrapping.
fn alias(policy: &PolicyRead, key: KeyCommitment, kind: fn(KeyCommitment) -> Protects, to: &ReceivingKey) -> (Envelope, Registration) {
    // Through the crate's inner door, as a world key's own wrap goes: what is sealed is a form of the key, and
    // the commitment is the typed key's own.
    let wraps = CapsuleContext::between_machines(kind(key));
    let under = crate::envelope::resolved(policy, wraps.by_role, wraps.declared, ELSEWHERE).unwrap().expect("the policy of the test writes this class");
    made(crate::envelope::seal_resolved(under, &wraps, to, ELSEWHERE, b"a bundle", b"the key, wrapped for another purpose", false, &mut getrandom::SysRng))
}

/// The door: every entry of Secret that seals to a public key answers the capsule WITH its registration, and the
/// registration states what the door knew: the capsule by the digest of its bytes, its kind and class, its point,
/// its recipient with the key records the holder finds its private halves by, and where it lives. Its stored form
/// reads back.
#[test]
fn every_door_that_seals_to_a_public_key_answers_the_capsule_with_its_registration() {
    let mut ks = Keystore::in_memory();
    let to = ks.receiving_key().unwrap();
    let policy = PolicyRead::never_changed();
    let (key, pad) = (WorldKey::fresh(), WorldKeyPad::fresh());
    let years = CapsuleContext { declared: Some(CapsuleClass::KeptForYears), ..CapsuleContext::between_machines(Protects::Payload) };
    let between = DeclaredClass::BetweenYourMachines;
    assert_eq!(seal_for(&policy, &years, &to, HAND_OVER, b"thing", b"plain").unwrap(), Sealing::Waits(WaitsFor::NotBuilt), "a purpose declared kept for years makes no capsule without a class, so none to register");
    let doors = [
        ("seal_for_machine", made(seal_for_machine(&policy, &to, HAND_OVER, b"thing", b"plain")), StoredKind::Payload, between, HAND_OVER.as_str()),
        ("seal_for, a key in a container", alias(&policy, key.key_commitment(), Protects::KeyInContainer, &to), StoredKind::InContainer, between, ELSEWHERE.as_str()),
        ("seal_world_key", made(seal_world_key(&policy, &to, &binding_of(&key), &key, &pad)), StoredKind::KeyWrap, between, "secret.world_key_wrap"),
        ("seal_value_for_custody", made(crate::custody::seal_value_for_custody(&policy, &to, &SecretValue::from_text("stand-in-token-0001"), b"request")), StoredKind::Payload, between, "secret.travelling_value"),
    ];
    let records: Vec<Id> = to.parts().iter().map(|(algorithm, public)| ks.part_key(*algorithm, public).expect("this keystore holds the part").0).collect();
    for (door, (capsule, registration), kind, class, purpose) in &doors {
        assert_eq!(registration.capsule, Id::of(PURPOSE_CAPSULE, &[capsule.as_bytes()]), "{door}");
        assert_eq!((registration.kind, registration.class, registration.purpose.as_str()), (*kind, *class, *purpose), "{door}");
        assert_eq!((&registration.list[..], registration.epoch, registration.cipher), (&[0x0301, 0x0302][..], 1, 0x0001), "{door}: its point and its payload cipher");
        assert_eq!(registration.recipient, to.id(), "{door}: its recipient");
        assert!(registration.key_records.is_empty() && records.len() == 2, "{door}: no signed key record was handed in, and that is its own case: never the keystore's handle in an id's place");
        let key_of = if *kind == StoredKind::Payload { KeyCommitment(registration.capsule) } else { key.key_commitment() };
        assert_eq!(registration.key, key_of, "{door}: a wrap stands under its key, a payload under its own capsule");
        assert!(matches!(in_inventory(capsule, Some(registration)), Ok(InInventory::Registered(found)) if found == registration), "{door}");
        assert_eq!(form::decode::<Registration>(&form::encode(registration).unwrap()), Ok(registration.clone()), "{door}: the stored form");
    }
    let another_thing = made(seal_for_machine(&policy, &to, HAND_OVER, b"another thing", b"plain")).1;
    let bound: BTreeSet<Id> = doors.iter().map(|door| door.1.1.bound_to).chain([another_thing.bound_to]).collect();
    assert_eq!(bound.len(), 5, "the two seals of one purpose and one thing are bound to the same; another purpose or another thing is bound elsewhere");
}

/// The one read: an alias of a key (the same key sealed under another purpose, for another machine's key, or in
/// a container) is found under that key, whatever order the registrations come in, and a registration handed in
/// twice is one way. A payload is the one way to its own content key.
#[test]
fn the_same_key_under_another_purpose_or_for_another_key_is_found_under_that_key() {
    let (to_a, to_b) = (Keystore::in_memory().receiving_key().unwrap(), Keystore::in_memory().receiving_key().unwrap());
    let policy = PolicyRead::never_changed();
    let (key, other, pad) = (WorldKey::fresh(), WorldKey::fresh(), WorldKeyPad::fresh());
    let registration = |made: (Envelope, Registration)| made.1;
    let wrap = registration(made(seal_world_key(&policy, &to_a, &binding_of(&key), &key, &pad)));
    let for_another_key = registration(made(seal_world_key(&policy, &to_b, &binding_of(&key), &key, &pad)));
    let under_another_purpose = registration(alias(&policy, key.key_commitment(), Protects::Key, &to_a));
    let in_a_container = registration(alias(&policy, key.key_commitment(), Protects::KeyInContainer, &to_b));
    let of_the_other = registration(made(seal_world_key(&policy, &to_a, &binding_of(&other), &other, &pad)));
    let payload = registration(made(seal_for_machine(&policy, &to_a, HAND_OVER, b"thing", b"plain")));
    let mut live = vec![payload.clone(), of_the_other.clone(), under_another_purpose.clone(), wrap.clone(), for_another_key.clone(), in_a_container.clone(), under_another_purpose.clone()];
    let ways = ways_to_every_key(&live);
    assert_eq!(ways.len(), 3, "three keys");
    let of_key = &ways[&key.key_commitment()];
    assert_eq!(of_key.len(), 4, "four ways to the one key; the registration handed in twice is one way");
    for way in [&wrap, &for_another_key, &under_another_purpose, &in_a_container] {
        assert!(of_key.contains(&way), "{} for {}", way.purpose, way.recipient.short());
    }
    let (purposes, recipients): (BTreeSet<&str>, BTreeSet<Id>) = of_key.iter().map(|way| (way.purpose.as_str(), way.recipient)).unzip();
    assert_eq!((purposes.len(), recipients.len()), (2, 2), "found across two purposes and two recipients");
    assert_eq!(ways[&other.key_commitment()], vec![&of_the_other]);
    assert_eq!(ways[&payload.key], vec![&payload], "a payload is the one way to its own content key");
    let in_order = ways.clone();
    let mut reversed = live.clone();
    reversed.reverse();
    assert_eq!(ways_to_every_key(&reversed), in_order, "the same in every order");
    // The alias retired (its row is no longer live): three ways are left, and the key is still found.
    live.retain(|way| *way != under_another_purpose);
    assert_eq!(ways_to_every_key(&live)[&key.key_commitment()].len(), 3);
}

/// The promise of what a registration holds: no run of bytes of the key, of the pad, of what was sealed or of the
/// receiving key's private half is in its stored form or in its print.
#[test]
fn a_registration_holds_no_byte_run_of_a_key_or_of_the_plain() {
    let to = Keystore::in_memory().receiving_key().unwrap();
    let policy = PolicyRead::never_changed();
    let key_bytes: [u8; 32] = Keystore::random(32).try_into().unwrap();
    let plain = Keystore::random(96);
    let pad = WorldKeyPad::fresh();
    let world_key = WorldKey::fresh();
    let wraps = [
        made(seal_for(&policy, &CapsuleContext::between_machines(Protects::Key(KeyCommitment::of(&key_bytes))), &to, ELSEWHERE, b"thing", &key_bytes)),
        made(seal_for_machine(&policy, &to, HAND_OVER, b"thing", &plain)),
        made(seal_world_key(&policy, &to, &binding_of(&world_key), &world_key, &pad)),
    ];
    assert_ne!(KeyCommitment::of(&key_bytes), KeyCommitment(Id::of(PURPOSE_CAPSULE, &[&key_bytes])), "a key's commitment and a capsule's id stand apart: no key is found under a payload's own entry");
    for (_, registration) in &wraps {
        let stored = form::encode(registration).unwrap();
        let shown = format!("{registration:?}");
        for secret in [&key_bytes[..], &plain[..], &pad.as_bytes()[..]] {
            for run in secret.windows(6) {
                assert!(!stored.windows(6).any(|held| held == run), "a run of secret bytes in the stored form");
                assert!(!shown.contains(&core_base::hex::encode(run)), "a run of secret bytes in the print");
            }
        }
        assert!(stored.len() < 400, "a registration is a few ids and names: {} bytes", stored.len());
    }
}

/// The promise to every vault that exists: a capsule with no registration is read as made before the inventory,
/// never as a fault, and opens as it did. A registration speaks for its own capsule only: one of other bytes, or
/// one that states another point than the capsule's header, is refused.
#[test]
fn a_capsule_made_before_the_inventory_is_read_as_made_before_and_opens_as_it_did() {
    let mut ks = Keystore::in_memory();
    let to = ks.receiving_key().unwrap();
    let policy = PolicyRead::never_changed();
    let (capsule, registration) = made(seal_for_machine(&policy, &to, HAND_OVER, b"thing", b"plain"));
    // As a build before the inventory left it: the capsule's bytes in a row, and no registration beside them.
    let stored = Envelope::from_bytes(capsule.as_bytes().to_vec()).unwrap();
    assert!(matches!(in_inventory(&stored, None), Ok(InInventory::MadeBefore)));
    assert_eq!(ks.open_sealed_for_this_machine(&policy, HAND_OVER, b"thing", &stored).unwrap(), b"plain", "no open asks for a registration");
    assert!(matches!(in_inventory(&stored, Some(&registration)), Ok(InInventory::Registered(_))));
    let of_another = made(seal_for_machine(&policy, &to, HAND_OVER, b"thing", b"plain")).1;
    let of_another_point = Registration { epoch: registration.epoch + 1, ..registration.clone() };
    let of_another_cipher = Registration { cipher: registration.cipher + 1, ..registration.clone() };
    for wrong in [&of_another, &of_another_point, &of_another_cipher] {
        assert_eq!(in_inventory(&stored, Some(wrong)).unwrap_err().word, words::REGISTRATION_OF_ANOTHER_CAPSULE);
    }
}

/// The reading of the inventory's hand-in, HIGH, and of the renewal piece, HIGH 3: a registration's key records are
/// the ids of the recipient's SIGNED key records, which the caller of the seal reads above Secret and hands in as
/// A stand-in for the notion that holds key records: its lookup of a slot answers these records, right or wrong
/// (so the seal's own check of an answer is met too). Which record is active is this state's to say, as it is
/// Machine's: a staged record is one the lookup does not answer.
struct Answers<'a>(&'a [HandedKeyRecord<'a>]);

impl ActiveKeyRecords for Answers<'_> {
    fn active_set(&self, _recipient: Id, _purpose: &str) -> Vec<HandedKeyRecord<'_>> {
        self.0.to_vec()
    }
}

/// ONE set: one active record for each part of the list, of one recipient and one purpose, each stating its part's
/// public bytes. "No record handed" is its own case: the list is empty, and no handle of a keystore stands in an
/// id's place. The seal looks the slot up in the state handed in (the third mend, MED on `inventory.rs:190`: no
/// record carries a flag that calls it active); an answer that is empty, partial, ambiguous or mismatched is
/// refused BEFORE anything is sealed.
#[test]
fn a_registration_carries_the_signed_key_records_handed_in_and_never_a_keystore_handle() {
    let mut ks = Keystore::in_memory();
    let to = ks.receiving_key().unwrap();
    let policy = PolicyRead::never_changed();
    let parts = to.parts();
    let record_id = |name: &str| Id::of(PURPOSE_CAPSULE_BOUND_TO, &[name.as_bytes()]);
    let handed: Vec<HandedKeyRecord> = parts.iter().zip(["the record of the first part", "the record of the second part"]).map(|((algorithm, public), name)| HandedKeyRecord { id: record_id(name), recipient: id("the recipient"), purpose: "test.receives_sealed", algorithm: *algorithm, public: &public[..] }).collect();
    let slot = Some((id("the recipient"), "test.receives_sealed"));
    let seal_to = |expected_slot, records: &[HandedKeyRecord]| seal_for(&policy, &CapsuleContext { key_records: Some(&Answers(records)), expected_slot, ..CapsuleContext::between_machines(Protects::Payload) }, &to, HAND_OVER, b"thing", b"plain");
    let seal = |records: &[HandedKeyRecord]| seal_to(slot, records);
    let handles: Vec<Id> = parts.iter().map(|(algorithm, public)| ks.part_key(*algorithm, public).expect("this keystore holds the part").0).collect();

    // Every part's record answered, in any order: their ids, in the list's order.
    let in_the_lists_order = vec![handed[0].id, handed[1].id];
    assert_eq!(made(seal(&handed)).1.key_records, in_the_lists_order);
    assert_eq!(made(seal(&[handed[1], handed[0]])).1.key_records, in_the_lists_order);
    assert!(in_the_lists_order.iter().all(|id| !handles.contains(id)));
    // No state handed: its own case, by its own name. A state that answers nothing for the slot is not that case.
    assert!(made(seal_for(&policy, &CapsuleContext { key_records: NO_KEY_RECORD_HANDED, ..CapsuleContext::between_machines(Protects::Payload) }, &to, HAND_OVER, b"thing", b"plain")).1.key_records.is_empty());
    // No active record in the slot; one part's alone (the other part's record is staged: the lookup does not
    // answer it); a record of another key's bytes or of another algorithm; two records of one algorithm with the
    // same bytes, in either order; another recipient's or purpose's.
    let other_bytes = vec![0x5a; handed[0].public.len()];
    let of_another_key = HandedKeyRecord { public: &other_bytes, ..handed[0] };
    let of_another_algorithm = HandedKeyRecord { algorithm: handed[1].algorithm, ..handed[0] };
    let a_second = HandedKeyRecord { id: record_id("a second record of the first part"), ..handed[0] };
    let of_another_recipient = HandedKeyRecord { recipient: id("another recipient"), ..handed[0] };
    let of_another_purpose = HandedKeyRecord { purpose: "test.signs", ..handed[0] };
    let not_one_set: [&[HandedKeyRecord]; 9] = [&[], &handed[..1], &handed[1..], &[of_another_key, handed[1]], &[of_another_algorithm, handed[1]], &[a_second, handed[0], handed[1]], &[handed[0], a_second, handed[1]], &[of_another_recipient, handed[1]], &[of_another_purpose, handed[1]]];
    for records in not_one_set {
        assert_eq!(seal(records).map(|_| ()).unwrap_err().word, words::KEY_RECORDS_NOT_ONE_ACTIVE_SET, "{records:?}");
    }
    // The second reading of the mend, MED (`inventory.rs:183`): the set is matched against the slot the caller
    // MEANT, not only against itself. Two active records with the right bytes that agree on another recipient or
    // another purpose are refused; so is one record's id handed for both algorithms, and a set with no slot named.
    let agreeing_on = |recipient: Id, purpose: &'static str| [HandedKeyRecord { recipient, purpose, ..handed[0] }, HandedKeyRecord { recipient, purpose, ..handed[1] }];
    let one_id_for_both = [handed[0], HandedKeyRecord { id: handed[0].id, ..handed[1] }];
    for records in [agreeing_on(id("another recipient"), "test.receives_sealed"), agreeing_on(id("the recipient"), "test.signs"), one_id_for_both] {
        assert_eq!(seal(&records).map(|_| ()).unwrap_err().word, words::KEY_RECORDS_NOT_ONE_ACTIVE_SET, "{records:?}");
    }
    assert_eq!(seal_to(None, &handed).map(|_| ()).unwrap_err().word, words::KEY_RECORDS_NOT_ONE_ACTIVE_SET, "a set with no slot named");
}

/// The reading of the inventory's hand-in, MED: the door that seals for any caller takes no label for a key
/// beside other bytes. A seal that says it wraps a key is made only where the bytes sealed ARE that key, so the
/// one read groups keys and not labels: unrelated plain is not registered as a way to a key, and a key is not
/// registered under another key's commitment. A payload is any plain.
#[test]
fn a_seal_that_says_it_wraps_a_key_is_refused_unless_the_bytes_sealed_are_that_key() {
    let to = Keystore::in_memory().receiving_key().unwrap();
    let policy = PolicyRead::never_changed();
    let (key, other): ([u8; 32], [u8; 32]) = (Keystore::random(32).try_into().unwrap(), Keystore::random(32).try_into().unwrap());
    for kind in [Protects::Key, Protects::KeyInContainer] {
        let wraps = |commitment: KeyCommitment, plain: &[u8]| seal_for(&policy, &CapsuleContext::between_machines(kind(commitment)), &to, ELSEWHERE, b"thing", plain);
        assert_eq!(made(wraps(KeyCommitment::of(&key), &key)).1.key, KeyCommitment::of(&key));
        for (what, plain) in [("unrelated plain", &b"the key, they say"[..]), ("another key", &other), ("the key with a byte more", &[&key[..], &[0]].concat())] {
            assert_eq!(wraps(KeyCommitment::of(&key), plain).unwrap_err().word, words::WRAP_NOT_OF_ITS_KEY, "{what}");
        }
    }
    assert!(matches!(seal_for_machine(&policy, &to, HAND_OVER, b"thing", &key).unwrap(), Sealing::Sealed(_)), "a payload is any plain");
}

/// Seam 3 (`pack-capsule-class`): the class a pack's declaration states for a sealed format reaches the seal, the
/// open and the registration, so the pack's capsule is in the inventory under its class from its first byte. The
/// declaration's class and the header's are one notion: each of the three maps to one of the three.
#[test]
fn a_packs_declared_class_reaches_the_seal_the_open_and_the_registration() {
    let formats = [SealedFormatDecl { purpose: Name::new("test.inventory.hand_over"), class: DeclaredClass::KeptForYears }];
    assert_eq!(declared_class(&formats, HAND_OVER), Some(CapsuleClass::KeptForYears));
    assert_eq!(declared_class(&formats, ELSEWHERE), None, "a purpose the pack declares no sealed format for");
    for declared in [DeclaredClass::KeptForYears, DeclaredClass::BetweenYourMachines, DeclaredClass::ToSomeoneElse] {
        assert_eq!(declared_form(wire_class(declared)), declared);
        assert_eq!(wire_class(declared).name().replace('-', ""), format!("{declared:?}").to_lowercase(), "the same class by its name at both levels");
    }
    let mut ks = Keystore::in_memory();
    let to = ks.receiving_key().unwrap();
    let policy = PolicyRead::never_changed();
    // A declared class other than the one today's form can state makes no capsule: the seal waits for the list
    // form, whose header carries the class. No open takes a class from its caller.
    let declared = declared_class(&formats, HAND_OVER);
    assert_eq!(seal_for(&policy, &CapsuleContext { declared, ..CapsuleContext::between_machines(Protects::Payload) }, &to, HAND_OVER, b"thing", b"plain").unwrap(), Sealing::Waits(WaitsFor::NotBuilt));
    // A purpose declared "between your machines" is sealed, registered under that class, and opened by the one door.
    let between = [SealedFormatDecl { purpose: Name::new("test.inventory.hand_over"), class: DeclaredClass::BetweenYourMachines }];
    let declared = declared_class(&between, HAND_OVER);
    let (capsule, registration) = made(seal_for(&policy, &CapsuleContext { declared, ..CapsuleContext::between_machines(Protects::Payload) }, &to, HAND_OVER, b"thing", b"plain"));
    assert_eq!(registration.class, DeclaredClass::BetweenYourMachines);
    assert_eq!(ks.open_sealed_for_this_machine(&policy, HAND_OVER, b"thing", &capsule).unwrap(), b"plain");
}

/// The reading of the renewal piece, MED on `envelope.rs`: the class and the policy are resolved FIRST. A seal
/// that waits (a class this form cannot carry, a policy that is not settled) hashes no claimed key and parses no
/// recipient's key: it answers the wait, also where the bytes handed in are not the key it was told it wraps.
#[test]
fn a_seal_that_waits_for_its_class_or_the_policy_reads_no_key_before_it_says_so() {
    let to = Keystore::in_memory().receiving_key().unwrap();
    let not_its_key = Protects::Key(KeyCommitment::of(&[7u8; 32]));
    let someone_else = CapsuleContext { by_role: CapsuleClass::ToSomeoneElse, ..CapsuleContext::between_machines(not_its_key) };
    assert_eq!(seal_for(&PolicyRead::never_changed(), &someone_else, &to, HAND_OVER, b"thing", &[9u8; 32]).unwrap(), Sealing::Waits(WaitsFor::NotBuilt));
    let pending = PolicyRead { standing: crate::PolicyStanding::Pending, ..PolicyRead::never_changed() };
    assert_eq!(seal_for(&pending, &CapsuleContext::between_machines(not_its_key), &to, HAND_OVER, b"thing", &[9u8; 32]).unwrap(), Sealing::Waits(WaitsFor::Pending));
    // Where the seal would be made, the check of the commitment stands as before.
    assert_eq!(seal_for(&PolicyRead::never_changed(), &CapsuleContext::between_machines(not_its_key), &to, HAND_OVER, b"thing", &[9u8; 32]).unwrap_err().word, words::WRAP_NOT_OF_ITS_KEY);
}

/// The reading of the renewal piece, MED on the hash of secret input: a key's commitment, a world key's commitment
/// and a known value's fingerprint are made by the hash that overwrites its buffer (`Id::of_secret`). It frames
/// as `Id::of` does and gives the same digest bytes, so no stored commitment or fingerprint changes.
#[test]
fn the_hash_for_secret_input_gives_the_same_id_as_the_plain_hash() {
    let long = vec![0x5a; 5000];
    let cases: [&[&[u8]]; 5] = [&[], &[b""], &[b"ab", b"c"], &[b"a", b"bc"], &[&long, b"the part after a part of several chunks"]];
    for parts in cases {
        assert_eq!(Id::of_secret(HAND_OVER, parts), Id::of(HAND_OVER, parts));
        assert_ne!(Id::of_secret(HAND_OVER, parts), Id::of_secret(ELSEWHERE, parts), "the purpose is framed");
    }
    let key = [7u8; 32];
    assert_eq!(KeyCommitment::of(&key).0, Id::of(PURPOSE_KEY_COMMITMENT, &[&key]));
}
