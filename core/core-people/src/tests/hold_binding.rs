//! Tests of the bindings of a hold (card T24): the machine that settles it is the machine at the
//! vault's root at its parents; a landing's enrolment and removals are bound to their own end; an
//! end that had seen a request does not land. And the act that erased a person, for Scope.

use super::*;
use core_vault::{ActId, Ancestry};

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

// Guards against a hold naming an attacker's machine to settle it, landing the way back on that machine's word.
#[test]
fn a_hold_counts_only_when_it_names_the_root_machine_to_settle_it() {
    let (mut v, _, rh) = hosted_with_kit();
    let h = Handed { recovery_wait: Some(1_000), ..v.as_owner() };
    let a = ask(&mut v);
    let elsewhere = open_hold(&v.part, a, Moment(0), 1_000, machine("there")).unwrap();
    assert_eq!(word(v.fold(&rh, elsewhere.act, &h)), words::HOLD_NAMES_NO_SETTLER);
    let a = ask(&mut v);
    let here = open_hold(&v.part, a, Moment(0), 1_000, machine("here")).unwrap();
    let hold = v.fold(&rh, here.act, &h).unwrap().id();
    assert_eq!(v.part.hold(&hold).unwrap().settles, machine("here"));
}

// Guards a landing taking over the account after the owner asked to cancel it.
#[test]
fn va_5_a_landing_that_had_seen_a_cancel_request_does_not_land() {
    let (mut v, dh, rh) = hosted_with_kit();
    let a = ask(&mut v);
    let start = open_hold(&v.part, a, Moment(0), 1_000, machine("here")).unwrap();
    let h = Handed { signer_machine: Some(machine("here")), recovery_wait: Some(1_000), ..v.as_owner() };
    let held = signed(&mut v.w, &rh, start.act, vec![], 0);
    let request = signed(&mut v.w, &dh, cancel_way_back(&{ let mut p = v.part.clone(); fold_act(&mut p, &held, &h).unwrap(); p }, held.id()).unwrap(), vec![held.id()], 10);
    let (mh, _) = v.w.key();
    let landed = ActDraft::of(KIND_WAY_BACK_ENDED, &WayBackEnd { hold: held.id(), how: HowEnded::Landed });
    let end = signed(&mut v.w, &mh, landed, vec![request.id()], 1_000);
    let ancestry = Ancestry::of([&held, &request, &end]);
    let mut p = v.part.clone();
    fold_act_at(&mut p, &held, &h, &ancestry).unwrap();
    fold_act_at(&mut p, &request, &h, &ancestry).unwrap();
    assert_eq!(word(fold_act_at(&mut p, &end, &h, &ancestry)), words::HOLD_NOT_WAITING);
    let cancelled = settle_hold(&p, held.id(), Moment(1_000)).unwrap().remove(0);
    let cancel = signed(&mut v.w, &mh, cancelled, vec![request.id()], 1_000);
    fold_act_at(&mut p, &cancel, &h, &Ancestry::of([&held, &request, &cancel])).unwrap();
    assert_eq!(p.hold(&held.id()).unwrap().state, WayBackState::Cancelled);
}
