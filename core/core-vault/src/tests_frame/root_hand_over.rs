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
