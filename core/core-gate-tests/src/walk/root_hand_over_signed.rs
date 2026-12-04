//! The root's hand-over through `call` (the outside reading of the signatures' second run, its third line; the
//! Gate's part): the act that hands the root on is signed under the root's own rule.

use super::bench::*;
use crate::core_body::part_b::vault::{HandPinnedRootOnArgs, HandRootOnArgs};
use core_secret::{DualSuite, Keystore, SignatureVerdict};

/// The promise: the Owner's `vault.hand_root_on`, confirmed, lands an act signed as a dual record (Ed25519 +
/// SLH-DSA) that this machine judges by the pins of the first act, carrying the next root's own proof of its pins;
/// Vault's fold counts it: the root is the key the act names, and its pins stand. The door: in a vault whose root is
/// pinned a hand-over WITHOUT the next root's proof is refused when it runs, before anything is signed, in Vault's word.
#[test]
fn the_roots_hand_over_is_signed_under_the_roots_rule() {
    let mut gate = start_a(&Folders::new());
    let mut next = Keystore::in_memory();
    let handle = next.generate();
    let to = next.public(&handle).expect("the next root's key");
    let root_before = gate.folded.vault.root_key().map(|root| root.key);
    let me = owner(&gate);
    let (unproven, _) = held(call(&mut gate, me, "hand the root on, unproven", "vault.hand_root_on", &HandRootOnArgs { to }, vault_place(), at(4_900)));
    let report = confirm_held(&mut gate, &unproven, at(4_910), |gate, a, t| call(gate, Caller::Owner, "confirm the unproven hand-over", "checkin.answer", a, vault_place(), t));
    assert!(report.refused.iter().any(|refusal| refusal.word == core_vault::words::ROOT_HAND_OVER_UNPROVEN), "{:?}", report.refused);
    assert_eq!(gate.folded.vault.root_key().map(|root| root.key), root_before, "nothing was signed: the root stands");

    let vault = gate.folded.vault.vault().expect("a rooted vault has an id");
    let pinned = core_vault::signer_pinned(&next, &handle, vault).expect("the next root proves its own pins where its key is kept");
    let me = owner(&gate);
    let (held_under, _) = held(call(&mut gate, me, "hand the root on", "vault.hand_root_on", &HandPinnedRootOnArgs { to, pinned }, vault_place(), at(5_000)));
    let me = owner(&gate);
    confirm_own(&mut gate, me, "confirm the hand-over", &held_under, at(5_010));
    let act = core_vault::log::acts(&gate.store.snapshot()).into_iter().find(|act| act.body.kind == core_vault::part::KIND_ROOT_HANDED_ON).expect("the hand-over is on the log");
    assert_eq!(act.signature.format(), core_secret::SIGNATURE_FORMAT_DUAL);
    assert_eq!(gate.folded.vault.verdict_of(&act), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa), "judged by the pins of the first act");
    assert_eq!(gate.folded.vault.root_key().map(|root| root.key), Some(to.id()), "the fold counts it: the root is the key it names");
    assert!(gate.folded.vault.pins_of(&to).is_some(), "the next root's pins stand from its hand-over on");
}
