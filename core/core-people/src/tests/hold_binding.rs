//! Tests of the bindings of a hold (card T24): the machine that settles it is the machine at the
//! vault's root at its parents; a landing's enrolment and removals are bound to their own end; an
//! end that had seen a request does not land. And the act that erased a person, for Scope.

use super::*;
use core_vault::{ActId};

fn signed(w: &mut World, by: &KeyHandle, d: ActDraft, parents: Vec<ActId>, at: u64) -> SignedAct {
    w.sign_after(by, d, parents, at)
}

/// Start B with the owner's first key and kit: the vault, the owner's device key, the kit's key.
fn hosted_with_kit() -> (Vault, KeyHandle, KeyHandle) {
    let (mut v, hh) = start_b();
    let (dh, rh) = first_owner_key_on_host(&mut v, &hh);
    (v, dh, rh)
}

fn ask(v: &mut Vault) -> WayBackAsk {
    let (nh, nk) = v.w.key();
    let possession = v.w.possession(&nh, v.first, KeyClass::Device);
    WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession, remove: vec![] }
}
