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

/// The promise: the pinned root's hand-over signed in format 2 makes the incoming key the root with the pins it
/// proved, so the new root's format-2 act counts as a dual verdict. The doors: the same hand-over signed in format 1
/// alone, one that names no pins of the incoming root, and one whose pins another key proved count for nothing.
#[test]
fn a_pinned_root_hands_over_only_signed_format_2_with_the_incoming_roots_proved_pins() {
    let (mut ks, k, chain, _) = rooted();
    let (next, next_public) = key(&mut ks);
    let (other, _) = key(&mut ks);
    let first = chain.first().clone();
    let pinned = PinnedRootHandedOn { handed: RootHandedOn { to: next_public }, pinned: signer_pinned(&ks, &next, chain.vault()).unwrap() };
    let handed = hand_over(&ks, &k, &chain, &pinned, Some(SignatureUse::Root));
    let mut body = Chain::after(first.clone()).next_body(OTHER_KIND, &"the new root's act", Moment(3));
    (body.signer, body.seq, body.parents) = (next_public, 1, vec![handed.id()]);
    let by_next = SignedAct::sign_for_use(body, &ks, &next, SignatureUse::PolicyAct).unwrap();
    let (part, verdicts) = fold(&[first.clone(), handed.clone(), by_next.clone()], None);
    assert!(verdicts.iter().all(|(_, r)| r.is_ok()), "{verdicts:?}");
    assert_eq!(part.root().map(|root| root.key), Some(next_public));
    assert_eq!(part.pins_of(&next_public), ks.signer_keys(&next));
    assert_eq!(part.verdict_of(&by_next), SignatureVerdict::Dual(DualSuite::Ed25519SlhDsa));

    let refused = |act: SignedAct| fold(&[first.clone(), act], None).1.last().unwrap().1.clone().unwrap_err().word;
    assert_eq!(refused(hand_over(&ks, &k, &chain, &pinned, None)), words::ROOT_HAND_OVER_UNPROVEN, "signed in format 1 alone");
    assert_eq!(refused(hand_over(&ks, &k, &chain, &pinned.handed, Some(SignatureUse::Root))), words::ROOT_HAND_OVER_UNPROVEN, "no pins of the incoming root");
    let anothers = PinnedRootHandedOn { pinned: signer_pinned(&ks, &other, chain.vault()).unwrap(), ..pinned };
    assert_eq!(refused(hand_over(&ks, &k, &chain, &anothers, Some(SignatureUse::Root))), words::BAD_SIGNATURE, "pins another key proved");
}
