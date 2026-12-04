//! The root's hand-over through `call` (the outside reading of the signatures' second run, its third line; the
//! Gate's part): the act that hands the root on is signed under the root's own rule.

use super::bench::*;
use crate::core_body::part_b::vault::HandRootOnArgs;
use core_secret::{DualSuite, Keystore, SignatureVerdict};

/// The promise: the Owner's `vault.hand_root_on`, confirmed, lands an act signed as a dual record (Ed25519 +
/// SLH-DSA) that this machine judges by the pins of the first act, and Vault's fold counts it: the root is the key
/// the act names.
#[test]
fn the_roots_hand_over_is_signed_under_the_roots_rule() {
    let mut gate = start_a(&Folders::new());
    let mut next = Keystore::in_memory();
    let handle = next.generate();
    let to = next.public(&handle).expect("the next root's key");
    let me = owner(&gate);
    let (held_under, _) = held(call(&mut gate, me, "hand the root on", "vault.hand_root_on", &HandRootOnArgs { to }, vault_place(), at(5_000)));
    let me = owner(&gate);
    confirm_own(&mut gate, me, "confirm the hand-over", &held_under, at(5_010));
    let act = core_vault::log::acts(&gate.store.snapshot()).into_iter().find(|act| act.body.kind == core_vault::part::KIND_ROOT_HANDED_ON).expect("the hand-over is on the log");
    assert_eq!(act.signature.format(), core_secret::SIGNATURE_FORMAT_DUAL);
    assert_eq!(gate.folded.vault.verdict_of(&act), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa), "judged by the pins of the first act");
    assert_eq!(gate.folded.vault.root_key().map(|root| root.key), Some(to.id()), "the fold counts it: the root is the key it names");
}
