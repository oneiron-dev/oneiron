//! The switch's piece 11 at the root: the first act pins the root's keys of every part and is signed in format 2; a
//! vault rooted before reads legacy until the root's one act signed both ways pins them.

use super::*;
use crate::part::{KIND_SIGNER_PINNED, PinnedFirstAct, PostQuantumPins};
use core_secret::{DualSuite, SignatureUse, SignatureVerdict};

/// An act of the chain's signer signed in `use_of`'s format, after the chain's last act.
fn next_for_use(ks: &Keystore, key: &KeyHandle, chain: &Chain, use_of: SignatureUse) -> SignedAct {
    SignedAct::sign_for_use(chain.next_body(Name::new("setting.value_set"), &"a value", Moment(2)), ks, key, use_of).unwrap()
}
