//! The switch's piece 11 through the Gate: an act on `vault.crypto_policy` is signed in format 2 under the policy's
//! rule and judged in the fold by the root's pins of the first act, at the line the policy in force asks; every
//! receipt that travels is signed by the machine's key, Ed25519 + ML-DSA-87, in a row of its own kind.

use super::*;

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
