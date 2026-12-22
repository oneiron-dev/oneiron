//! THE PIN BEFORE THE BINDING through the Gate's entries (the switch review, a key bound after a raise): every
//! flow that enrols or binds a person's device key signs the offer of that key's own post-quantum keys before the act
//! that binds it, so a key that comes in after line 2 was raised states the policy at line 2. The pins are the flow's:
//! the key's own proof, made where the key is kept, handed in with the verb's arguments.

use super::bench::*;
use super::crypto_policy::next_revision;
use crate::core_body::part_a::setting::SlotValue;
use crate::{Gate};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::SettingPlace;

/// The Owner raises the signature line to format 2 (the pinned root, his one key, signs it as a dual record).
fn raised(gate: &mut Gate, t: u64) -> Policy {
    let me = owner(gate);
    let second = Policy { signed_as: 2, ..next_revision(&Policy::default_of_the_build()) };
    let set = SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: second.to_value() };
    done(call(gate, me, "the Owner raises the line to format 2", "setting.set", &set, vault_place(), at(t)));
    second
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

fn in_force(gate: &mut Gate, t: u64) -> core_decls::setting::Value {
    let me = owner(gate);
    let read: crate::core_body::part_a::setting::ValueInForce = done_as(call(gate, me, "the policy in force", "setting.read", &KEY_CRYPTO_POLICY, vault_place(), at(t)));
    read.value
}
