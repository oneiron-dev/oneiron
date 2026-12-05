//! The line an act on the crypto policy meets is judged by its signer's pins AMONG ITS OWN ANCESTORS in the fold (the
//! second readings of the switch's join 4, LOW fold.rs:1217,1224): a dual act and its signer's pin act, folded in
//! every order of arrival, give the same verdicts.

use super::*;
use core_secret::SignatureUse;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::{SettingActPayload, SettingPlace, SlotWrite};

/// The tables of a build that declares the policy's key, as `policy_line`'s.
fn policy_tables() -> Arc<Tables> {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys = vec![core_secret::policy::key()];
    let mut tables = core_pack::put_together_with(&core, &[], &core_secret::policy::supplied_rules_by_verdict()).expect("the core with the policy's key");
    // The pin line's tests build what the default build keeps closed: the raise of the line is allowed here.
    tables.line_raise_allowed = true;
    Arc::new(tables)
}

/// The policy act's payload: `value` at the vault, replacing `seen`.
fn policy_payload(value: &Policy, seen: &[ActId]) -> Vec<u8> {
    SettingActPayload { writes: vec![SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, &value.to_value(), seen.iter().map(|s| s.0).collect())] }.encode()
}

/// An act of the root signed in the policy act's format (2), after `parents`.
fn dual(a: &mut StartA, payload: Vec<u8>, mut parents: Vec<ActId>) -> SignedAct {
    let signer = a.owner_pub;
    let seq = a.s.seq.entry(signer).or_insert(0);
    *seq += 1;
    parents.sort();
    let body = ActBody { vault: Some(a.vault), kind: core_setting::ACT_SET, payload, signer, seq: *seq, parents, at: Moment(10 + *seq), actor: None };
    SignedAct::sign_for_use(body, &a.s.ks, &a.owner, SignatureUse::PolicyAct).expect("the keystore signs")
}

/// The promise: the root's dual act that SAW its pin act meets format 2 and may ask it of the next act, whichever of
/// the two arrives first; the root's act written before the pin act (it did not see it) is judged by the classical
/// key alone, so it may not ask format 2 (nobody raises a line they cannot themselves meet: the switch review's first
/// HIGH), and counts for nothing in every order of arrival of the three.
#[test]
fn a_dual_act_meets_the_line_by_the_pin_act_among_its_ancestors_in_every_order_of_arrival() {
    let m = TestMachine::new(&policy_tables(), false);
    let mut a = start_a(&m);
    let revision_1 = Policy::default_of_the_build();
    let raise = Policy { signed_as: 2, ..revision_1.next_revision() };
    let base = a.acts.clone();
    let owner = a.owner;
    // One signer's acts form a chain, so the act that did not see the pin is the one written before it; a dual act of
    // a signer with no pin among its ancestors is refused by Vault's frame, so it is signed format 1.
    let before = a.s.sign(&owner, a.vault, core_setting::ACT_SET, policy_payload(&raise, &[]), vec![base.last().expect("start A").id()]);
    let pins = core_vault::signer_pinned(&a.s.ks, &owner, a.vault).expect("the root's keys");
    let pinned = a.s.sign(&owner, a.vault, core_vault::part::KIND_SIGNER_PINNED, postcard::to_allocvec(&pins).expect("a pin encodes"), vec![before.id()]);
    let after = dual(&mut a, policy_payload(&raise, &[before.id()]), vec![pinned.id()]);
    let m = every_arrival_order_on(&policy_tables(), &base, &[pinned.clone(), after.clone(), before.clone()]);
    assert_eq!(log::verdict(&m.view(), &pinned.id()), Some(Verdict::Counted), "the pin");
    assert_eq!(log::verdict(&m.view(), &after.id()), Some(Verdict::Counted), "the dual act that saw the pin");
    assert_eq!(log::verdict(&m.view(), &before.id()), Some(Verdict::CountsForNothing(core_secret::words::POLICY_LINE_ABOVE_ITS_OWN)), "the act before the pin");
}
