//! The switch's piece 11 at the root's hand-over: a root whose keys are pinned hands the root on only by its own dual
//! signature under the root's rule, and the act names the incoming root's post-quantum keys with that root's proof.

use super::*;
use crate::part::{KIND_ROOT_HANDED_ON, PinnedRootHandedOn, RootHandedOn};
use core_secret::{DualSuite, SignatureUse, SignatureVerdict};

fn hand_over<T: serde::Serialize>(ks: &Keystore, k: &KeyHandle, chain: &Chain, payload: &T, use_of: Option<SignatureUse>) -> SignedAct {
    let body = chain.next_body(KIND_ROOT_HANDED_ON, payload, Moment(2));
    match use_of {
        Some(use_of) => SignedAct::sign_for_use(body, ks, k, use_of),
        None => SignedAct::sign(body, ks, k),
    }
    .unwrap()
}

// Another key's proved pins must not install a new root judged by keys it never proved.
#[test]
fn a_hand_over_installs_only_the_incoming_roots_own_proved_pins() {
    let (mut ks, k, chain, _) = rooted();
    let (_, next_public) = key(&mut ks);
    let (other, _) = key(&mut ks);
    let anothers = PinnedRootHandedOn { handed: RootHandedOn { to: next_public }, pinned: signer_pinned(&ks, &other, chain.vault()).unwrap() };
    let handed = hand_over(&ks, &k, &chain, &anothers, Some(SignatureUse::Root));
    let (part, verdicts) = fold(&[chain.first().clone(), handed], None);
    assert_eq!(verdicts.last().unwrap().1.clone().unwrap_err().word, words::BAD_SIGNATURE, "pins another key proved for the incoming root");
    assert_eq!(part.root().map(|root| root.key), Some(ks.public(&k).unwrap()), "the incoming root is not installed");
}

// A stolen classical key alone must not hand a pinned root to an attacker's chosen root.
#[test]
fn a_pinned_root_hands_over_only_by_dual_signature_naming_the_incoming_pins() {
    let (mut ks, k, chain, _) = rooted();
    let (next, next_public) = key(&mut ks);
    let pinned = PinnedRootHandedOn { handed: RootHandedOn { to: next_public }, pinned: signer_pinned(&ks, &next, chain.vault()).unwrap() };
    let refused = |act: SignedAct| fold(&[chain.first().clone(), act], None).1.last().unwrap().1.clone().unwrap_err().word;
    assert_eq!(refused(hand_over(&ks, &k, &chain, &pinned, None)), words::ROOT_HAND_OVER_UNPROVEN, "signed in format 1 alone");
    assert_eq!(refused(hand_over(&ks, &k, &chain, &pinned.handed, Some(SignatureUse::Root))), words::ROOT_HAND_OVER_UNPROVEN, "dual signed but names no pins of the incoming root");
}
