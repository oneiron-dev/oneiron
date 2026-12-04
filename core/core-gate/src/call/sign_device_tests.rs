//! The door of "sign this first" for an act of a use that writes a dual record (the outside reading of the
//! signatures' second run, call/sign.rs:283): what a caller's own device hands in is judged by that device key's
//! trusted pins, for the use the frame was asked for.

use super::*;
use core_rows::scope::Moment;
use core_secret::{Keystore, SignatureUse, SignerKeys};
use core_setting::{SettingActPayload, SettingPlace, SlotWrite};

/// The promise: a pinned device's act on the encryption policy, signed as the policy's rule writes (Ed25519 +
/// SLH-DSA), is taken, which the door before this mend refused (it judged by the classical key alone). The doors:
/// the same frame signed classically alone by a PINNED device is not taken for that use; a dual record judged by
/// another key's pins is not taken; a key with no pins is taken at format 1 and never at format 2.
#[test]
fn a_devices_act_on_the_policy_is_judged_by_the_devices_pins_for_that_use() {
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let signer = device.public(&key).expect("made");
    let pins = device.signer_keys(&key).expect("kept");
    let policy = core_secret::policy::Policy::default_of_the_build().to_value();
    let payload = SettingActPayload { writes: vec![SlotWrite::set(core_secret::policy::KEY_CRYPTO_POLICY, SettingPlace::Vault, &policy, Vec::new())] }.encode();
    assert_eq!(signature_use_of(&core_setting::ACT_SET, &payload), SignatureUse::PolicyAct);
    // A batch that states the policy (the rooting's batch among them) is a policy act too (the second readings of the
    // switch's join 3, LOW crypto_policy.rs:60): one answer, `writes_the_policy`, for the signer and the fold.
    assert_eq!(signature_use_of(&core_setting::ACT_BATCH, &payload), SignatureUse::PolicyAct);
    let other_key = SettingActPayload { writes: vec![SlotWrite::set(core_base::register::Name::new("vault.another_key"), SettingPlace::Vault, &policy, Vec::new())] }.encode();
    assert_eq!(signature_use_of(&core_setting::ACT_BATCH, &other_key), SignatureUse::FrequentAct, "a batch of other keys stays a frequent act");
    let vault = core_vault::VaultId(core_base::fingerprint::Id::of(core_base::fingerprint::Purpose::new("gate.a_vault_in_a_test"), &[b"v"]));
    let frame = ActBody { vault: Some(vault), kind: core_setting::ACT_SET, payload, signer, seq: 1, parents: Vec::new(), at: Moment(10), actor: None };
    let dual = SignedAct::sign_for_use(frame.clone(), &device, &key, SignatureUse::PolicyAct).expect("the device signs");
    let classical = SignedAct::sign(frame, &device, &key).expect("the device signs");

    assert!(!dual.verify(), "the door before: a dual act never counted by the classical key alone");
    assert!(device_signed_for(&dual, SignatureUse::PolicyAct, Some(&pins)));
    assert!(!device_signed_for(&classical, SignatureUse::PolicyAct, Some(&pins)), "a pinned device signs a policy act as its rule writes");
    assert!(device_signed_for(&classical, SignatureUse::FrequentAct, Some(&pins)), "a frequent act stays format 1");

    let mut other = Keystore::in_memory();
    let others = other.generate();
    let forged = SignerKeys { classical: signer, ..other.signer_keys(&others).expect("kept") };
    assert!(!device_signed_for(&dual, SignatureUse::PolicyAct, Some(&forged)), "another key's pins prove nothing");
    assert!(device_signed_for(&classical, SignatureUse::PolicyAct, None), "no pins: format 1, and the fold's line judges it");
    assert!(!device_signed_for(&dual, SignatureUse::PolicyAct, None), "no pins: a dual record proves nothing here");
}
