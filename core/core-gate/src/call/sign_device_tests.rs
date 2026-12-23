//! The door of "sign this first" for an act of a use that writes a dual record (the outside reading of the
//! signatures' second run, call/sign.rs:283): what a caller's own device hands in is judged by that device key's
//! trusted pins, for the use the frame was asked for.

use super::*;
use core_rows::scope::Moment;
use core_secret::{Keystore, SignatureUse, SignerKeys};
use core_setting::{SettingActPayload, SettingPlace, SlotWrite};

// Guards against a format-1 device act being counted for a policy use its pins never vouched for.
#[test]
fn a_devices_act_on_the_policy_is_judged_by_the_devices_pins_for_that_use() {
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let signer = device.public(&key).expect("made");
    let pins = device.signer_keys(&key).expect("kept");
    let policy = core_secret::policy::Policy::default_of_the_build().to_value();
    let payload = SettingActPayload {
        writes: vec![SlotWrite::set(
            core_secret::policy::KEY_CRYPTO_POLICY,
            SettingPlace::Vault,
            &policy,
            Vec::new(),
        )],
    }
    .encode();
    assert_eq!(
        signature_use_of(&core_setting::ACT_SET, &payload),
        SignatureUse::PolicyAct
    );
    let vault = core_vault::VaultId(core_base::fingerprint::Id::of(
        core_base::fingerprint::Purpose::new("gate.a_vault_in_a_test"),
        &[b"v"],
    ));
    let frame = ActBody {
        vault: Some(vault),
        kind: core_setting::ACT_SET,
        payload,
        signer,
        seq: 1,
        parents: Vec::new(),
        at: Moment(10),
        actor: None,
    };
    let dual = SignedAct::sign_for_use(frame.clone(), &device, &key, SignatureUse::PolicyAct)
        .expect("the device signs");
    let classical = SignedAct::sign(frame, &device, &key).expect("the device signs");
    assert!(
        device_signed_for(&dual, SignatureUse::PolicyAct, Some(&pins)),
        "a dual record under the pinned keys counts for the policy use"
    );
    assert!(
        !device_signed_for(&classical, SignatureUse::PolicyAct, Some(&pins)),
        "a pinned device's format-1 act does not count for the policy use"
    );
    assert!(
        device_signed_for(&classical, SignatureUse::FrequentAct, Some(&pins)),
        "a frequent act stays format 1"
    );
}
