//! The switch's piece 11 through the Gate: an act on `vault.crypto_policy` is signed in format 2 under the policy's
//! rule and judged in the fold by the root's pins of the first act, at the line the policy in force asks; every
//! receipt that travels is signed by the machine's key, Ed25519 + ML-DSA-87, in a row of its own kind.

use super::*;
use crate::types::{CallAnswer, CallReq};
use crate::walk::crypto_policy::next_revision;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_secret::{DualSuite, SignatureVerdict};
use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotRead, SlotWrite};

/// The promise: the Owner's act that asks format 2 of every act after it is itself a dual record of the policy's rule,
/// judged by the root's pins, and its commit's receipt is signed Ed25519 + ML-DSA-87. The door: an act on the policy
/// signed in format 1 alone after that line counts for nothing, and the line stays.
#[test]
fn an_act_on_the_policy_is_signed_format_2_judged_by_the_roots_pins_and_its_receipt_is_signed() {
    // A build that ALLOWS the raise of the line: the default build keeps it closed (`policy_line_raise_not_built`).
    let mut gate = opened(Gate::open_request(OpenRequest::from(args(StoreAt::InMemory, Keystore::in_memory(), Start::OwnersKey)).line_raise_allowed(true)));
    let place = core_vault::log::log_place();
    let slot = SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault };
    let in_force = |gate: &Gate| gate.folded.setting.read(&slot, &gate.tables.keys, &SlotRead::NoRow).map(|(read, _)| read);
    let second = Policy { signed_as: 2, ..next_revision(&Policy::default_of_the_build()) };
    let call = CallId::of(&[b"the Owner asks format 2 of the next act"]);
    let presented = gate.present_signing_key(call, at(1_100)).expect("the Owner's key is this machine's");
    let args = crate::core_body::part_a::setting::SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: second.to_value() };
    let input = core_pack_api::ActInput { args: postcard::to_allocvec(&args).expect("encodes"), ..Default::default() }.encode();
    let answer = gate.call(CallReq { call, verb: crate::core_body::part_a::setting::SET, input, presented, for_whom: None, place }, at(1_100));
    assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
    assert_eq!(in_force(&gate), Some(SlotRead::Value(second.to_value())));

    let view = gate.store.snapshot();
    let act = core_vault::log::acts(&view).into_iter().find(|act| act.body.kind == core_setting::ACT_SET).expect("the act on the policy");
    assert_eq!(act.signature.format(), core_secret::SIGNATURE_FORMAT_DUAL);
    assert_eq!(gate.folded.vault.verdict_of(&act), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa), "judged by the root's pins");
    let machine = crate::open::read_machine_key(&view).expect("this machine's key");
    let keys = gate.keystore.signer_keys(&core_secret::KeyHandle(machine.id())).expect("kept here");
    let verdicts: Vec<SignatureVerdict> = crate::commit::every_receipt(&view)
        .iter()
        .filter(|receipt| receipt.acts.contains(&act.id()))
        .map(|receipt| crate::commit::read_receipt_signature(&view, &receipt.id).map_or(SignatureVerdict::Refused, |signed| crate::commit::verify_receipt(receipt, &signed, &keys)))
        .collect();
    assert_eq!(verdicts, vec![SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87)], "the act's commit has one receipt, signed");

    let third = next_revision(&second);
    let payload = SettingActPayload { writes: vec![SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, &third.to_value(), gate.folded.setting.heads(&slot))] }.encode();
    let classical = sign_chain(&gate, vec![(None, core_setting::ACT_SET, payload)], at(1_200));
    assert_eq!(classical[0].signature.format(), core_secret::SIGNATURE_FORMAT);
    let _ = commit_signed(&mut gate, b"an act on the policy signed classically alone", classical, Batch::new(), at(1_200));
    assert_eq!(in_force(&gate), Some(SlotRead::Value(second.to_value())), "below the line of revision 2: it counts for nothing");
}

/// THE GATE ON THE RAISE through the Gate's entry, under the DEFAULT build: the Owner (the pinned root) asks format 2
/// of the next act and the door refuses before anything is signed, in the gate's own word; a format-2 act on the policy
/// at line 1 is still signed by the pinned root and counts, and the line in force stays 1.
#[test]
fn under_the_default_build_the_owners_call_asking_line_2_is_refused_at_the_door() {
    let mut gate = open(Start::OwnersKey);
    let place = core_vault::log::log_place();
    let slot = SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault };
    let ask = |gate: &mut Gate, what: &[u8], value: &Policy, t: u64| {
        let call = CallId::of(&[what]);
        let presented = gate.present_signing_key(call, at(t)).expect("the Owner's key is this machine's");
        let args = crate::core_body::part_a::setting::SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: value.to_value() };
        let input = core_pack_api::ActInput { args: postcard::to_allocvec(&args).expect("encodes"), ..Default::default() }.encode();
        gate.call(CallReq { call, verb: crate::core_body::part_a::setting::SET, input, presented, for_whom: None, place }, at(t))
    };
    let second = Policy { signed_as: 2, ..next_revision(&Policy::default_of_the_build()) };
    match ask(&mut gate, b"the Owner asks format 2 under the default build", &second, 1_100) {
        CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, core_secret::words::POLICY_LINE_RAISE_NOT_BUILT),
        other => panic!("refused at the door: {other:?}"),
    }
    assert!(!core_vault::log::acts(&gate.store.snapshot()).iter().any(|act| act.body.kind == core_setting::ACT_SET), "nothing is signed");
    let at_line_1 = next_revision(&Policy::default_of_the_build());
    assert!(matches!(ask(&mut gate, b"the Owner states the policy at line 1", &at_line_1, 1_200), CallAnswer::Done { .. }));
    let read = gate.folded.setting.read(&slot, &gate.tables.keys, &SlotRead::NoRow).map(|(read, _)| read);
    assert_eq!(read, Some(SlotRead::Value(at_line_1.to_value())));
    let act = core_vault::log::acts(&gate.store.snapshot()).into_iter().find(|act| act.body.kind == core_setting::ACT_SET).expect("the act on the policy");
    assert_eq!(act.signature.format(), core_secret::SIGNATURE_FORMAT_DUAL, "the pinned root signs format 2 at line 1");
}

/// The door beside `walk::the_roots_hand_over_is_signed_under_the_roots_rule` (the Gate's tests through its
/// entries): the use an act is signed for with a key kept here. The root's hand-over is the root's use; a key with
/// no pins in Vault's fold signs no dual record, which no machine could judge: it signs format 1.
#[test]
fn a_key_with_no_pins_signs_format_1_and_the_roots_hand_over_is_the_roots_use() {
    use crate::call::sign::{signature_use_of, use_signed_here};
    use core_secret::SignatureUse;
    let gate = open(Start::OwnersKey);
    let root = gate.folded.vault.root().expect("rooted").key;
    let payload = postcard::to_allocvec(&core_vault::part::RootHandedOn { to: root }).expect("encodes");
    let hand_over = core_vault::part::KIND_ROOT_HANDED_ON;
    assert_eq!(signature_use_of(&hand_over, &payload), SignatureUse::Root);
    let pins = gate.folded.vault.pins_of(&root);
    assert!(pins.is_some(), "a vault rooted now pins its root");
    assert_eq!(use_signed_here(pins.as_ref(), &hand_over, &payload), SignatureUse::Root);
    assert_eq!(use_signed_here(None, &hand_over, &payload), SignatureUse::FrequentAct, "no pins: format 1");
}
