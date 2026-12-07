//! THE PIN BEFORE THE BINDING through the Gate's entries (the switch review, a key bound after a raise): every
//! flow that enrols or binds a person's device key signs the offer of that key's own post-quantum keys before the act
//! that binds it, so a key that comes in after line 2 was raised states the policy at line 2. The pins are the flow's:
//! the key's own proof, made where the key is kept, handed in with the verb's arguments.

use super::bench::*;
use super::crypto_policy::next_revision;
use crate::core_body::part_a::setting::SlotValue;
use crate::core_body::part_b::people::{EnrolKeyArgs, EnrolPinnedKeyArgs, WayBackArgs, WayBackPinnedArgs, WayBackStarted};
use crate::{CallAnswer, Gate};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_secret::KeyHandle;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::SettingPlace;
use core_vault::SignedAct;

/// Start A on a build that ALLOWS the raise of the line (`OpenRequest::line_raise_allowed`): the pin line's flows build
/// what the default build keeps closed.
fn start_a_raise_allowed(f: &Folders) -> Gate {
    let keystore = core_secret::Keystore::open(&f.keys()).expect("the keystore opens");
    let request = crate::open::OpenRequest::from(args(crate::open::StoreAt::Folder(f.store()), keystore, crate::open::Start::OwnersKey, at(1_000)));
    opened(Gate::open_request(request.line_raise_allowed(true)))
}

/// THE GATE ON THE RAISE, the offer under the DEFAULT build: the Owner enrols a device key handing its pins in; the
/// Gate signs no offer of them (the pins of a second key are not built yet) and the enrolment counts at line 1 without
/// it, so a device that always hands its pins in is not stuck; the key holds no pins and no offer is in the log.
#[test]
fn under_the_default_build_an_enrolment_with_pins_is_signed_without_its_offer_and_counts() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let device = Device::new();
    let key = device.keys.public(&device.key).expect("the device's key");
    let enrol = EnrolPinnedKeyArgs { person: first_person(&gate), key, class: KeyClass::Device, possession: Some(possession(&gate, &device)), pinned: pinned(&gate, &device) };
    let (enrolment, _) = held(call(&mut gate, me, "enrol the device with its pins", "people.enrol_key", &enrol, vault_place(), at(2_200)));
    confirm_own(&mut gate, me, "confirm the device", &enrolment, at(2_201));
    assert_eq!(gate.folded.people.person_of_key(&key), Some(first_person(&gate)), "the enrolment counts");
    assert!(gate.folded.vault.pins_of(&key).is_none(), "the key holds no pins under the default build");
    let offers = core_vault::log::acts(&gate.store.snapshot()).into_iter().filter(|act| core_vault::offered_pins(act).is_some_and(|(offered, _)| offered == key)).count();
    assert_eq!(offers, 0, "no offer of the key's pins is signed");
}

/// The Owner raises the signature line to format 2 (the pinned root, his one key, signs it as a dual record).
fn raised(gate: &mut Gate, t: u64) -> Policy {
    let me = owner(gate);
    let second = Policy { signed_as: 2, ..next_revision(&Policy::default_of_the_build()) };
    let set = SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: second.to_value() };
    done(call(gate, me, "the Owner raises the line to format 2", "setting.set", &set, vault_place(), at(t)));
    second
}

/// A device's key states `policy` through the door "sign this first": the Gate frames the act, the device signs it
/// for the use this Gate's fold judges it by, hands it in and tells the same call again.
fn device_states(gate: &mut Gate, device: &Device, name: &str, policy: &Policy, t: u64) -> CallAnswer {
    let set = SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: policy.to_value() };
    let key = device.keys.public(&device.key).expect("the device's key");
    let mut answer = call_from_device(gate, device, name, "setting.set", &set, vault_place(), at(t));
    for round in 1..4 {
        if !matches!(&answer, CallAnswer::Refused { refusal, receipt: None } if refusal.word == crate::words::SIGN_THIS_FIRST) {
            break;
        }
        let call = crate::types::CallId::of(&[name.as_bytes()]);
        let pins = gate.folded.vault.pins_of(&key);
        let signed = frames_for_device(gate, device, name, at(t + round))
            .into_iter()
            .map(|frame| {
                // The Gate's own rule of the use (`call::sign::use_signed_here`): a policy act by a pinned key is dual.
                let policy_act = pins.is_some() && core_gate_read::crypto_policy::writes_the_policy(&frame.kind, &frame.payload);
                let use_of = if policy_act { core_secret::SignatureUse::PolicyAct } else { core_secret::SignatureUse::FrequentAct };
                SignedAct::sign_for_use(frame, &device.keys, &device.key, use_of).expect("the device signs")
            })
            .collect();
        gate.hand_signed_acts(call, signed);
        answer = call_from_device(gate, device, name, "setting.set", &set, vault_place(), at(t + round));
    }
    answer
}

fn possession(gate: &Gate, device: &Device) -> core_secret::Signature {
    let key = device.keys.public(&device.key).expect("the device's key");
    let statement = possession_message(gate.folded.vault.vault(), first_person(gate), key, KeyClass::Device);
    device.keys.sign(&device.key, PURPOSE_KEY_POSSESSION, &statement).expect("the device proves it holds its key")
}

/// The device's own proof of its post-quantum keys for this vault, made on the device.
fn pinned(gate: &Gate, device: &Device) -> core_vault::part::SignerPinned {
    core_vault::signer_pinned(&device.keys, &device.key, gate.folded.vault.vault().expect("rooted")).expect("the device's post-quantum keys")
}

/// The promise (a key vouched by a key): after the raise, the Owner enrols his new device's key with the device's own
/// pins; the Gate signs their offer with his key BEFORE the enrolment, the enrolment builds on it, and the device
/// states the policy at line 2. Before the mend no flow signed a pin and every act of that key on the policy was
/// refused below the line. The door: the same enrolment with no pins while line 2 stands is refused in Vault's word
/// `vault.pin_first`, and nothing is enrolled.
#[test]
fn a_key_the_owner_vouches_for_after_the_raise_pins_by_the_flow_and_states_the_policy_at_line_2() {
    let f = Folders::new();
    let mut gate = start_a_raise_allowed(&f);
    let second = raised(&mut gate, 2_000);
    let me = owner(&gate);
    let device = Device::new();
    let key = device.keys.public(&device.key).expect("the device's key");

    let bare = EnrolKeyArgs { person: first_person(&gate), key, class: KeyClass::Device, possession: Some(possession(&gate, &device)) };
    let refused = match call(&mut gate, me, "enrol the device with no pins", "people.enrol_key", &bare, vault_place(), at(2_100)) {
        CallAnswer::Held { held, .. } => {
            let report = confirm_held(&mut gate, &held, at(2_101), |gate, a, t| call(gate, me, "confirm the bare enrolment", "checkin.answer", a, vault_place(), t));
            report.refused.first().map(|r| r.word.clone())
        }
        other => Some(word(other)),
    };
    assert_eq!(refused, Some(core_vault::words::PIN_FIRST), "an Owner's key with no pins is not bound while line 2 stands");
    assert_eq!(gate.folded.people.person_of_key(&key), None, "nothing is enrolled");

    let enrol = EnrolPinnedKeyArgs { person: first_person(&gate), key, class: KeyClass::Device, possession: Some(possession(&gate, &device)), pinned: pinned(&gate, &device) };
    let (enrolment, _) = held(call(&mut gate, me, "enrol the device with its pins", "people.enrol_key", &enrol, vault_place(), at(2_200)));
    confirm_own(&mut gate, me, "confirm the device", &enrolment, at(2_201));
    assert_eq!(gate.folded.people.person_of_key(&key), Some(first_person(&gate)));
    assert!(gate.folded.vault.pins_of(&key).is_some(), "the device's pins stand from its enrolment");
    let view = gate.store.snapshot();
    let offer = core_vault::log::acts(&view).into_iter().find(|act| core_vault::offered_pins(act).is_some_and(|(k, _)| k == key)).expect("the offer is in the log");
    let root = gate.folded.vault.root().expect("rooted").key;
    assert_eq!(offer.body.signer, root, "signed by the key that vouches: the Owner's");

    let third = next_revision(&second);
    assert!(device_states(&mut gate, &device, "the new device states the policy", &third, 2_300).is_done());
    assert_eq!(in_force(&mut gate, 2_400), third.to_value(), "his act at line 2 counts");
}

/// The promise (the way back after a lost root device): line 2 stands, the device that holds the root is lost (it
/// stays the root: an end never takes the root's standing), and the Owner starts the way back from a new device with
/// that device's own pins. The hold is signed on top of their offer, the landing that enrols the key builds on both,
/// and the new device states the policy at line 2. Before the mend the landing bound a key with no pins, which could
/// never sign at the line.
#[test]
fn after_a_lost_root_device_the_way_back_pins_the_new_key_and_it_states_the_policy_at_line_2() {
    let f = Folders::new();
    let mut gate = start_a_raise_allowed(&f);
    let second = raised(&mut gate, 2_000);
    let first = first_person(&gate);
    let root = gate.folded.people.recovery_root_of(&first).expect("start A has a recovery root");
    let device = Device::new();
    let new_key = device.keys.public(&device.key).expect("the new key");
    let way = WayBackPinnedArgs { person: first, new_key, class: KeyClass::Device, possession: possession(&gate, &device), remove: Vec::new(), pinned: pinned(&gate, &device) };
    let started: WayBackStarted = done_as(call(&mut gate, Caller::Key(KeyHandle(root.id())), "way back", "people.start_way_back", &way, vault_place(), at(2_100)));
    assert!(gate.folded.vault.pins_of(&new_key).is_none(), "nothing pins before the landing binds the key");
    let report = gate.tick(at(started.due.0 + 1), crate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(gate.folded.people.person_of_key(&new_key), Some(first), "the new device's key speaks for the Owner");
    assert!(gate.folded.vault.pins_of(&new_key).is_some(), "its pins stand from the landing");

    let third = next_revision(&second);
    assert!(device_states(&mut gate, &device, "the new device states the policy", &third, started.due.0 + 10).is_done());
    assert_eq!(in_force(&mut gate, started.due.0 + 20), third.to_value(), "the Owner states the policy at line 2 without the root");
}

/// The Gate's own offer: the new key is kept on THIS machine (the keystore that holds the recovery root the box
/// released), so the way back's call hands no pins and the Gate makes them where it keeps the key, signs their offer
/// with the recovery root before the hold, and the landing pins the key.
#[test]
fn a_way_back_to_a_key_this_machine_keeps_is_pinned_by_the_gates_own_offer() {
    let f = Folders::new();
    let mut gate = start_a_raise_allowed(&f);
    raised(&mut gate, 2_000);
    let first = first_person(&gate);
    let root = gate.folded.people.recovery_root_of(&first).expect("start A has a recovery root");
    let handle = gate.keystore.generate();
    let new_key = gate.keystore.public(&handle).expect("kept here");
    let statement = possession_message(gate.folded.vault.vault(), first, new_key, KeyClass::Device);
    let possession = gate.keystore.sign(&handle, PURPOSE_KEY_POSSESSION, &statement).expect("the new key proves it");
    let way = WayBackArgs { person: first, new_key, class: KeyClass::Device, possession, remove: Vec::new() };
    let started: WayBackStarted = done_as(call(&mut gate, Caller::Key(KeyHandle(root.id())), "way back", "people.start_way_back", &way, vault_place(), at(2_100)));
    let report = gate.tick(at(started.due.0 + 1), crate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(gate.folded.people.person_of_key(&new_key), Some(first));
    assert!(gate.folded.vault.pins_of(&new_key).is_some(), "the Gate's own offer pinned it at the landing");
}

fn in_force(gate: &mut Gate, t: u64) -> core_decls::setting::Value {
    let me = owner(gate);
    let read: crate::core_body::part_a::setting::ValueInForce = done_as(call(gate, me, "the policy in force", "setting.read", &KEY_CRYPTO_POLICY, vault_place(), at(t)));
    read.value
}
