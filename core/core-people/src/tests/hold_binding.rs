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

/// A hold counts only when the machine it names to settle it is the machine at the vault's root
/// at its parents, handed in: the payload's word alone proves nothing.
#[test]
fn t24_a_hold_that_names_another_machine_than_the_root_machine_counts_for_nothing() {
    let (mut v, _, rh) = hosted_with_kit();
    let h = Handed { recovery_wait: Some(1_000), ..v.as_owner() };
    let a = ask(&mut v);
    let elsewhere = open_hold(&v.part, a, Moment(0), 1_000, machine("there")).unwrap();
    assert_eq!(word(v.fold(&rh, elsewhere.act, &h)), words::HOLD_NAMES_NO_SETTLER);
    let a = ask(&mut v);
    let here = open_hold(&v.part, a, Moment(0), 1_000, machine("here")).unwrap();
    assert_eq!(word(v.fold(&rh, here.act.clone(), &Handed { root_machine: None, ..h })), words::HOLD_NAMES_NO_SETTLER, "with no root machine handed, no hold counts");
    let hold = v.fold(&rh, here.act, &h).unwrap().id();
    assert_eq!(v.part.hold(&hold).unwrap().settles, machine("here"));
}

/// VA-5: an end "landed" that had seen a counted request to cancel is refused; the settling
/// machine answers that request with "cancelled".
#[test]
fn va_5_a_landing_that_had_seen_a_request_to_cancel_does_not_count() {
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

/// Scope's `erased`: the part says which act put a person out, and whether an act was written
/// after it.
#[test]
fn the_act_that_puts_a_person_out_is_the_one_that_erased_them() {
    let (mut v, oh, _) = start_a();
    let m = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let h = v.with_power();
    let (mh, _) = v.enrol(&oh, m, KeyClass::Device, &h).unwrap();
    assert!(v.part.erased_by(&m).is_empty());
    let mv = put_out(&v.store.snapshot(), &v.part, m, PutOutHow::Leave, place(), true).unwrap();
    let out = v.fold(&mh, mv.act.unwrap(), &v.handed()).unwrap();
    assert_eq!(v.part.erased_by(&m), vec![out.id()]);
    let later = signed(&mut v.w, &oh, ActDraft::of(Name::new("scope.line"), &1u8), vec![out.id()], 5);
    let before = signed(&mut v.w, &oh, ActDraft::of(Name::new("scope.line"), &1u8), vec![], 5);
    let ancestry = Ancestry::of([&out, &later, &before]);
    assert!(v.part.erased_before(&m, &later.body.parents, &ancestry));
    assert!(!v.part.erased_before(&m, &before.body.parents, &ancestry), "an act written before the put-out did not see it");
    assert!(!v.part.erased_before(&v.first, &later.body.parents, &ancestry));
}
