use super::*;
use core_vault::Ancestry;

#[test]
fn a_hold_counts_only_when_it_names_the_root_machine_to_settle_it() {
    let (mut v, _, rh) = hosted_with_kit();
    let h = Handed { recovery_wait: Some(1_000), ..v.as_owner() };
    let a = way_back_ask(&mut v, vec![]);
    let elsewhere = open_hold(&v.part, a, Moment(0), 1_000, machine("there")).unwrap();
    assert_eq!(word(v.fold(&rh, elsewhere.act, &h)), words::HOLD_NAMES_NO_SETTLER);
    let a = way_back_ask(&mut v, vec![]);
    let here = open_hold(&v.part, a, Moment(0), 1_000, machine("here")).unwrap();
    let hold = v.fold(&rh, here.act, &h).unwrap().id();
    assert_eq!(v.part.hold(&hold).unwrap().settles, machine("here"));
}

// Guards a landing taking over the account after the owner asked to cancel it.
#[test]
fn va_5_a_landing_that_had_seen_a_cancel_request_does_not_land() {
    let (mut v, dh, rh) = hosted_with_kit();
    let a = way_back_ask(&mut v, vec![]);
    let start = open_hold(&v.part, a, Moment(0), 1_000, machine("here")).unwrap();
    let h = Handed { signer_machine: Some(machine("here")), recovery_wait: Some(1_000), ..v.as_owner() };
    let held = v.w.sign_after(&rh, start.act, vec![], 0);
    let mut waiting = v.part.clone();
    fold_act(&mut waiting, &held, &h).unwrap();
    let cancel = cancel_way_back(&waiting, held.id()).unwrap();
    let request = v.w.sign_after(&dh, cancel, vec![held.id()], 10);
    let (mh, _) = v.w.key();
    let landed = ActDraft::of(KIND_WAY_BACK_ENDED, &WayBackEnd { hold: held.id(), how: HowEnded::Landed });
    let end = v.w.sign_after(&mh, landed, vec![request.id()], 1_000);
    let ancestry = Ancestry::of([&held, &request, &end]);
    let mut p = v.part.clone();
    fold_act_at(&mut p, &held, &h, &ancestry).unwrap();
    fold_act_at(&mut p, &request, &h, &ancestry).unwrap();
    assert_eq!(word(fold_act_at(&mut p, &end, &h, &ancestry)), words::HOLD_NOT_WAITING);
    let cancelled = settle_hold(&p, held.id(), Moment(1_000)).unwrap().remove(0);
    let cancel = v.w.sign_after(&mh, cancelled, vec![request.id()], 1_000);
    fold_act_at(&mut p, &cancel, &h, &Ancestry::of([&held, &request, &cancel])).unwrap();
    assert_eq!(p.hold(&held.id()).unwrap().state, WayBackState::Cancelled);
}
