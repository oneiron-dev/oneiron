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
