//! The line an act's signature meets is judged by its signer's pins AMONG ITS OWN ANCESTORS (the second readings of
//! the switch's join 3, MED fold.rs:1224 with part.rs:253): a pin made by an act it did not see is not its pin, so
//! the verdict is the same whether the pin was folded before it or not.

use super::*;
use crate::part::KIND_SIGNER_PINNED;
use core_secret::{DualSuite, SignatureUse, SignatureVerdict};

/// An act of `k`'s signed in the policy act's format (2), with these parents.
fn dual_after(ks: &Keystore, k: &KeyHandle, vault: VaultId, seq: u64, mut parents: Vec<ActId>) -> SignedAct {
    parents.sort();
    let body = ActBody { vault: Some(vault), kind: Name::new("setting.value_set"), payload: postcard::to_allocvec(&"a value").unwrap(), signer: ks.public(k).unwrap(), seq, parents, at: Moment(3), actor: None };
    SignedAct::sign_for_use(body, ks, k, SignatureUse::PolicyAct).unwrap()
}

/// The promise: of two acts signed format 2 by a root rooted before format 2, the one written after the root's pin
/// is judged Dual and the one written beside it (it did not see the pin) is judged by the classical key alone, on
/// a part that folded the pin either way; the part's pins folded so far would call both Dual.
#[test]
fn an_acts_verdict_takes_its_signers_pins_from_its_own_ancestors_alone() {
    let mut ks = Keystore::in_memory();
    let (k, kp) = key(&mut ks);
    let before = SignedAct::sign(start::first_act_body(kp, [5; 32], RootedBy::OwnerKey, Moment(1)), &ks, &k).unwrap();
    let mut chain = Chain::after(before.clone());
    let payload = signer_pinned(&ks, &k, chain.vault()).unwrap();
    chain.sign_next(&ks, &k, KIND_SIGNER_PINNED, &payload, Moment(2)).unwrap();
    let pin = chain.acts()[1].clone();
    let after = dual_after(&ks, &k, chain.vault(), 3, vec![pin.id()]);
    let beside = dual_after(&ks, &k, chain.vault(), 3, vec![before.id()]);
    let (part, verdicts) = fold(&[before.clone(), pin.clone()], None);
    assert!(verdicts.iter().all(|(_, r)| r.is_ok()), "{verdicts:?}");
    let ancestry = Ancestry::of(&[before, pin, after.clone(), beside.clone()]);
    assert_eq!(part.verdict_of(&beside), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa), "by the pins folded so far");
    assert_eq!(part.verdict_among(&after, &ancestry), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa), "the pin is its ancestor");
    assert_eq!(part.verdict_among(&beside, &ancestry), beside.verify_verdict(&core_secret::SignerKeys::classical_only(kp)), "not its pin: the classical key alone");
    assert_ne!(part.verdict_among(&beside, &ancestry), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa));
}
