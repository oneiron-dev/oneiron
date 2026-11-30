//! Tests of the design mend of 1 Dec 2026: the recovery wait kept by the vault (card T24) and the
//! one answer "whom does this signer prove" (card T23). Each proves a promise of VA-5 or a door.

use super::*;
use crate::whom::{At, ProvedBy, SignerSeen, whom_signer_proves};
use core_vault::{ActId, Ancestry};

/// Start B with the owner's first key and kit. Returns the host's key, the owner's device key and
/// the recovery root's authority key.
fn hosted_with_kit() -> (Vault, KeyHandle, KeyHandle, KeyHandle) {
    let (mut v, hh) = start_b();
    let (dh, rh) = first_owner_key_on_host(&mut v, &hh);
    (v, hh, dh, rh)
}

/// What the opener of a hold asks: a new key, and `lost` to remove.
fn ask(v: &mut Vault, lost: Vec<PublicKey>) -> (WayBackAsk, PublicKey) {
    let (nh, nk) = v.w.key();
    let possession = v.w.possession(&nh, v.first, KeyClass::Device);
    (WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession, remove: lost }, nk)
}

fn signed(w: &mut World, by: &KeyHandle, d: ActDraft, parents: Vec<ActId>, at: u64) -> SignedAct {
    w.seq += 1;
    let signer = w.ks.public(by).unwrap();
    SignedAct::sign(d.body(Some(w.vault), signer, w.seq, parents, Moment(at)), &w.ks, by).unwrap()
}

/// The values the Gate hands for an act the settling machine `here` signed.
fn from_here(v: &Vault, wait: u64) -> Handed {
    Handed { signer_machine: Some(machine("here")), recovery_wait: Some(wait), ..v.as_owner() }
}

#[test]
fn t24_the_boxs_key_enrols_nothing_removes_nothing_and_proves_nobody() {
    let (mut v, _, dh, rh) = hosted_with_kit();
    let h = v.as_owner();
    let device = v.w.ks.public(&dh).unwrap();
    let (nh, nk) = v.w.key();
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    let enrol = enrol_key(&v.part, v.first, nk, KeyClass::Device, Some(poss)).unwrap();
    // The authority key alone is what the recovery box releases: every act but a hold is refused.
    assert_eq!(word(v.fold(&rh, enrol.clone(), &h)), words::BOX_OPENS_A_HOLD_ONLY);
    assert_eq!(word(v.fold(&rh, remove_key(&v.part, v.first, device).unwrap(), &h)), words::BOX_OPENS_A_HOLD_ONLY);
    let (xh, xk) = v.w.key();
    let xposs = v.w.possession(&xh, v.first, KeyClass::RecoveryRoot);
    let (_, second) = v.w.key();
    let new_root = set_recovery_root_keys(&v.part, v.first, xk, Some(second), Some(xposs)).unwrap();
    assert_eq!(word(v.fold(&rh, new_root, &h)), words::BOX_OPENS_A_HOLD_ONLY);
    assert_eq!(word(v.fold(&rh, switch_back_to_sign_in(&v.part), &h)), words::BOX_OPENS_A_HOLD_ONLY);
    // It gives nothing: for every other notion (Grant's give, a project's seal) it proves nobody.
    let give = signed(&mut v.w, &rh, ActDraft::of(Name::new("grant.give"), &7u8), vec![], 0);
    let ancestry = Ancestry::new();
    assert_eq!(whom_signer_proves(&v.part, &v.rooting, &SignerSeen { at: At::Now, ..SignerSeen::of(&v.part, &give.body, &ancestry) }), None);
    // As a caller it proves its person for use only: never for owning, never where a key is asked for.
    let ch = challenge(41);
    let as_caller = prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&rh, &ch)).unwrap();
    assert_eq!((as_caller.person, as_caller.strength, as_caller.owner_grade), (v.first, Strength::HostWord, false));
    assert_eq!(as_caller.at_least(Strength::LimitedKey).unwrap_err().word, words::PROOF_TOO_WEAK);
    assert!(prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&dh, &ch)).unwrap().owner_grade, "the owner's device key still does");
    // The same key with the seed's second signature is the kit, and proves the owner.
    let kit_give = v.w.sign_kit_on(&rh, ActDraft::of(Name::new("grant.give"), &7u8), vec![], 0);
    let seen = SignerSeen { at: At::Now, ..SignerSeen::of(&v.part, &kit_give.body, &ancestry) };
    let proves = whom_signer_proves(&v.part, &v.rooting, &seen).unwrap();
    assert_eq!((proves.person, proves.by), (v.first, ProvedBy::Kit { owner_grade: true }));
    // A second signature made for another act does not carry over.
    let mut moved = give.body.clone();
    moved.payload = kit_give.body.payload.clone();
    moved.seq += 7;
    assert!(!v.part.signed_by_kit(&moved));
}

#[test]
fn t24_the_kit_lands_at_once_and_cancels_a_hold() {
    let (mut v, _, dh, rh) = hosted_with_kit();
    let lost = v.w.ks.public(&dh).unwrap();
    let h = v.as_owner();
    // A hold opened by the box. The kit asks to cancel it; the settling machine ends it: final.
    let (a, held_key) = ask(&mut v, vec![lost]);
    let start = open_hold(&v.part, a, Moment(0), 1_000, machine("here")).unwrap();
    let hold = v.fold(&rh, start.act, &from_here(&v, 1_000)).unwrap().id();
    let request = v.fold_kit(&rh, cancel_way_back(&v.part, hold).unwrap(), &h).unwrap().id();
    let (mh, _) = v.w.key();
    assert_eq!(settle_hold(&v.part, hold, Moment(1)).unwrap(), vec![ActDraft::of(KIND_WAY_BACK_ENDED, &WayBackEnd { hold, how: HowEnded::Cancelled { request } })]);
    v.settle(&mh, hold, 1, &h).unwrap();
    assert_eq!(v.part.hold(&hold).unwrap().state, WayBackState::Cancelled);
    assert_eq!(word(settle_hold(&v.part, hold, Moment(5_000))), words::HOLD_NOT_WAITING);
    // The kit enrols the new key and removes the lost one with no wait.
    let (nh, nk) = v.w.key();
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    v.fold_kit(&rh, enrol_key(&v.part, v.first, nk, KeyClass::Device, Some(poss)).unwrap(), &h).unwrap();
    v.fold_kit(&rh, remove_key(&v.part, v.first, lost).unwrap(), &h).unwrap();
    assert_eq!((v.part.person_of_key(&nk), v.part.person_of_key(&lost), v.part.person_of_key(&held_key)), (Some(v.first), None, None));
    assert!(v.part.key_record(&nk).unwrap().owner_grade);
    check_commit(&v.part, &v.rooting, &[v.first]).unwrap();
}

#[test]
fn t24_a_hold_at_wait_0_lands_in_its_own_commit() {
    let (mut v, _, dh, rh) = hosted_with_kit();
    let lost = v.w.ks.public(&dh).unwrap();
    let (a, nk) = ask(&mut v, vec![lost]);
    // The opener does not pick the wait: an end that is not the stamp plus the wait in force is
    // refused, and so is every hold while no wait is handed in.
    let early = open_hold(&v.part, a.clone(), Moment(0), 0, machine("here")).unwrap();
    assert_eq!(word(v.fold(&rh, early.act.clone(), &from_here(&v, RECOVERY_WAIT_DEFAULT_MS))), words::WAIT_NOT_IN_FORCE);
    assert_eq!(word(v.fold(&rh, early.act, &v.as_owner())), words::WAIT_NOT_IN_FORCE);
    // The wait is any length the Setting holds, not one of the four offered.
    let odd = open_hold(&v.part, a.clone(), Moment(0), 4_321, machine("here")).unwrap();
    assert_eq!(odd.due, Moment(4_321));
    let odd_act = signed(&mut v.w, &rh, odd.act, vec![], 0);
    fold_act(&mut v.part.clone(), &odd_act, &from_here(&v, 4_321)).unwrap();
    // At wait 0 the end is the hold's own stamp: every act of the landing carries that stamp, so
    // the settling machine's Gate can write them in the commit that opens the hold.
    let start = open_hold(&v.part, a, Moment(0), 0, machine("here")).unwrap();
    assert_eq!(start.due, Moment(0));
    let h = from_here(&v, 0);
    let hold = v.fold(&rh, start.act, &h).unwrap().id();
    let (mh, _) = v.w.key();
    assert_eq!(v.settle(&mh, hold, start.due.0, &h).unwrap(), 3);
    assert_eq!((v.part.person_of_key(&nk), v.part.person_of_key(&lost)), (Some(v.first), None));
    assert_eq!(v.part.hold(&hold).unwrap().state, WayBackState::Landed);
}

#[test]
fn t24_a_landing_counts_only_from_the_settling_machine_and_past_the_end() {
    let (mut v, _, dh, rh) = hosted_with_kit();
    let lost = v.w.ks.public(&dh).unwrap();
    let (a, nk) = ask(&mut v, vec![lost]);
    let start = open_hold(&v.part, a, Moment(0), 1_000, machine("here")).unwrap();
    let hold = v.fold(&rh, start.act, &from_here(&v, 1_000)).unwrap().id();
    let landing = ActDraft::of(KIND_WAY_BACK_ENDED, &WayBackEnd { hold, how: HowEnded::Landed });
    let (mh, _) = v.w.key();
    let past = |v: &Vault| Handed { now: Moment(1_000), ..from_here(v, 1_000) };
    // Before the end, by the end's own stamp.
    assert_eq!(word(v.fold(&mh, landing.clone(), &Handed { now: Moment(999), ..from_here(&v, 1_000) })), words::WAIT_NOT_OVER);
    // Another machine of the vault, and the owner's own device key, end nothing.
    let other = Handed { signer_machine: Some(machine("there")), signer_is_machine: true, ..past(&v) };
    assert_eq!(word(v.fold(&mh, landing.clone(), &other)), words::NO_VOUCHER);
    let no_machine = Handed { signer_machine: None, ..past(&v) };
    assert_eq!(word(v.fold(&dh, landing.clone(), &no_machine)), words::NO_VOUCHER);
    // Before the end "landed" counts, the settling machine enrols and removes nothing.
    let enrol = ActDraft::of(KIND_KEY_ENROLLED, &KeyEnrolment { person: v.first, key: nk, class: KeyClass::Device, possession: Some(v.part.hold(&hold).unwrap().possession.clone()) });
    let removal = ActDraft::of(KIND_KEY_REMOVED, &KeyRemoval { person: v.first, key: lost });
    let h = past(&v);
    assert!(v.fold(&mh, enrol.clone(), &h).is_err());
    assert!(v.fold(&mh, removal.clone(), &h).is_err());
    let end = v.fold(&mh, landing.clone(), &h).unwrap().id();
    assert_eq!(word(v.fold(&mh, landing, &h)), words::HOLD_NOT_WAITING, "a hold is settled once");
    // A landing's enrolment and removal that do not name their own end among their parents
    // count for nothing, from the settling machine too (card T24).
    assert_eq!(word(v.fold(&mh, enrol.clone(), &h)), words::NO_VOUCHER);
    assert!(v.fold(&mh, removal.clone(), &h).is_err());
    v.w.after = vec![end];
    // The end changes no key. The enrolment and the removal are acts of their own, from the
    // settling machine only, and for nothing but what the hold names.
    assert_eq!((v.part.person_of_key(&nk), v.part.person_of_key(&lost)), (None, Some(v.first)));
    assert!(v.fold(&mh, enrol.clone(), &other).is_err());
    assert!(v.fold(&mh, removal.clone(), &other).is_err());
    let (xh, xk) = v.w.key();
    let xposs = v.w.possession(&xh, v.first, KeyClass::Device);
    let another = ActDraft::of(KIND_KEY_ENROLLED, &KeyEnrolment { person: v.first, key: xk, class: KeyClass::Device, possession: Some(xposs) });
    assert!(v.fold(&mh, another, &h).is_err());
    let root = v.part.recovery_root_of(&v.first).unwrap();
    assert!(v.fold(&mh, ActDraft::of(KIND_KEY_REMOVED, &KeyRemoval { person: v.first, key: root }), &h).is_err());
    let before = v.part.clone();
    v.fold(&mh, enrol, &h).unwrap();
    v.fold(&mh, removal, &h).unwrap();
    assert_eq!((v.part.person_of_key(&nk), v.part.person_of_key(&lost)), (Some(v.first), None));
    assert_eq!(v.part.ended_since(&before), vec![Ended::Key(lost)], "each removal of a landing is an end (card T2)");
}

#[test]
fn t24_a_cancel_from_an_owner_key_that_was_offline_arrives_after_the_landing() {
    let (mut v, _, dh, rh) = hosted_with_kit();
    let (a, nk) = ask(&mut v, vec![]);
    let start = open_hold(&v.part, a, Moment(0), 1_000, machine("here")).unwrap();
    let h = Handed { now: Moment(0), ..from_here(&v, 1_000) };
    let held = signed(&mut v.w, &rh, start.act, vec![], 0);
    let base = {
        let mut p = v.part.clone();
        fold_act_at(&mut p, &held, &h, &Ancestry::of([&held])).unwrap();
        p
    };
    let hold = held.id();
    let (mh, _) = v.w.key();
    // The settling machine lands at the end, having seen no request. The owner's device, offline
    // since the hold, asks to cancel without having seen the landing.
    let mut landing = settle_hold(&base, hold, Moment(1_000)).unwrap();
    let end = signed(&mut v.w, &mh, landing.remove(0), vec![hold], 1_000);
    let enrol = signed(&mut v.w, &mh, landing.remove(0), vec![end.id()], 1_000);
    let request = signed(&mut v.w, &dh, cancel_way_back(&base, hold).unwrap(), vec![hold], 400);
    let ancestry = Ancestry::of([&held, &end, &enrol, &request]);
    let fold = |order: [&SignedAct; 3]| {
        let mut p = base.clone();
        let words: Vec<_> = order.iter().map(|act| fold_act_at(&mut p, act, &h, &ancestry).err().map(|r| r.word)).collect();
        (p, words)
    };
    // Whichever arrives first, every act gets the same verdict and the two machines hold the SAME
    // part: the landing stands, the new key is in, the request changed nothing and was too late.
    let (landed_first, w1) = fold([&end, &enrol, &request]);
    let (request_first, w2) = fold([&request, &end, &enrol]);
    assert_eq!((&w1, &w2), (&vec![None, None, None], &vec![None, None, None]));
    assert_eq!(landed_first, request_first);
    let record = landed_first.hold(&hold).unwrap();
    assert_eq!((record.state, landed_first.person_of_key(&nk)), (WayBackState::Landed, Some(v.first)));
    assert!(record.too_late(&request.id()));
    assert_eq!(word(cancel_way_back(&landed_first, hold)), words::CANCEL_TOO_LATE, "a machine that holds the end tells the writer at once");
    // A request that reached the settling machine before the end: its one end is "cancelled",
    // and names the request. An end that names a request it had not seen counts for nothing.
    let mut p = base.clone();
    fold_act_at(&mut p, &request, &h, &ancestry).unwrap();
    let cancelled = settle_hold(&p, hold, Moment(500)).unwrap();
    assert_eq!(cancelled.len(), 1);
    let blind = signed(&mut v.w, &mh, cancelled[0].clone(), vec![hold], 500);
    let saw = signed(&mut v.w, &mh, cancelled[0].clone(), vec![request.id()], 500);
    let ancestry = Ancestry::of([&held, &request, &blind, &saw]);
    assert_eq!(fold_act_at(&mut p, &blind, &h, &ancestry).unwrap_err().word, words::HOLD_NOT_WAITING);
    fold_act_at(&mut p, &saw, &h, &ancestry).unwrap();
    assert_eq!((p.hold(&hold).unwrap().state, p.person_of_key(&nk)), (WayBackState::Cancelled, None));
    assert!(!p.hold(&hold).unwrap().too_late(&request.id()));
}

// ---------------------------------------------------------------------------------------------
// Card T23: whom a signer proves
// ---------------------------------------------------------------------------------------------

fn proves(v: &Vault, key: PublicKey) -> Option<(PersonId, ProvedBy)> {
    let seen = SignerSeen { key, kit_second: false, at: At::Now };
    whom_signer_proves(&v.part, &v.rooting, &seen).map(|p| (p.person, p.by))
}

#[test]
fn pe_12_a_second_member_with_a_key_acts_as_herself_on_our_host() {
    let (mut v, hh) = start_b();
    let host = v.w.ks.public(&hh).unwrap();
    let member = v.invite_and_accept(&hh, v.first, PersonKind::Human);
    let h = v.handed();
    let (mh, mk) = v.enrol(&hh, member, KeyClass::Device, &h).unwrap();
    // Enrolled on our host's word, the key proves nobody until she binds it herself (PE-6).
    assert_eq!(proves(&v, mk), None);
    let enrolled = v.part.key_standing_acts(&mk).0.expect("the key's standing has a start");
    let binding = signed(&mut v.w, &mh, bind_own_key(&v.part, member, mk).unwrap(), vec![enrolled], 20);
    fold_act_at(&mut v.part, &binding, &h, &Ancestry::of([&binding])).unwrap();
    assert_eq!(proves(&v, mk), Some((member, ProvedBy::Key { class: KeyClass::Device, owner_grade: false, limited: false })));
    // Her act is judged for HER power, never for the first Owner's or our host's.
    let hers = signed(&mut v.w, &mh, ActDraft::of(Name::new("grant.give"), &1u8), vec![binding.id()], 30);
    assert_eq!(power_judged_for(&v.part, &hers), Some(member));
    // An act that saw only the key's enrolment by our host, and not her own binding, is signed by
    // a key that spoke for nobody yet (PE-6): the standing of a hosted key starts at its binding.
    let unbound = signed(&mut v.w, &mh, ActDraft::of(Name::new("grant.give"), &3u8), vec![enrolled], 30);
    let ancestry = Ancestry::of([&binding, &hers, &unbound]);
    assert_eq!(whom_signer_proves(&v.part, &v.rooting, &SignerSeen::of(&v.part, &hers.body, &ancestry)).map(|p| p.person), Some(member));
    assert_eq!(whom_signer_proves(&v.part, &v.rooting, &SignerSeen::of(&v.part, &unbound.body, &ancestry)), None);
    // Signed from a state that had not seen her key's start, the same key proves nobody (VA-11).
    let before = signed(&mut v.w, &mh, ActDraft::of(Name::new("grant.give"), &2u8), vec![], 30);
    assert_eq!(whom_signer_proves(&v.part, &v.rooting, &SignerSeen::of(&v.part, &before.body, &ancestry)), None);
    // Our host's key stays the first Owner's sign-in, and only while the vault holds no owner key.
    assert_eq!(proves(&v, host), Some((v.first, ProvedBy::FirstOwnerSignIn)));
    first_owner_key_on_host(&mut v, &hh);
    assert_eq!(proves(&v, host), None);
    // Put out, she is proved by nothing.
    let power = v.with_power();
    v.fold(&mh, ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: member, how: PutOutHow::Leave }), &power).unwrap();
    assert_eq!(proves(&v, mk), None);
}

#[test]
fn pe_12_a_rented_nodes_sign_in_proves_nobody() {
    // A vault rooted by the owner's own key, run on a rented node: the node's key is no host of ours.
    let (mut v, _, _) = start_a();
    let (node, node_key) = v.w.key();
    assert_eq!(proves(&v, node_key), None);
    let ch = challenge(40);
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&node, v.first, &ch))), words::NOT_HOSTED);
    // On a vault we host, a sign-in vouched for by any key but our host's proves nobody either.
    let (mut b, _) = start_b();
    let (other, other_key) = b.w.key();
    assert_eq!(proves(&b, other_key), None);
    assert_eq!(word(prove(&b.part, &b.rooting, &ch, &b.w.sign_in(&other, b.first, &ch))), words::BAD_PROOF);
}

// ---------------------------------------------------------------------------------------------
// Card T2: ends, and the joins with Vault, Project and Scope
// ---------------------------------------------------------------------------------------------

#[test]
fn t2_each_end_says_what_it_took_and_the_holder_of_the_root_is_always_among_the_taken() {
    assert_eq!(ends(&KIND_KEY_REMOVED), Some(STANDING_KEY));
    assert_eq!(ends(&KIND_PERSON_PUT_OUT), Some(STANDING_PERSON_IN));
    assert_eq!(ends(&KIND_HUMAN_BINDING), Some(STANDING_HOST_WORD_FOR_OWNING));
    assert!(ACT_KINDS.iter().filter(|k| ends(k).is_some()).count() == 3, "no other kind of People's is an end");
    // Two Owners on a vault the first one's key roots: whichever of them an end names, and
    // however many keys they hold, every key of theirs is handed to Vault's `end_spares_root`,
    // so the root's holder is always seen.
    for extra_keys in 0..4 {
        let (mut v, oh, _) = start_a();
        let root = v.rooting.root_key().unwrap();
        let power = Handed { power: Power::Holds, ..v.as_owner() };
        for _ in 0..extra_keys {
            v.enrol(&oh, v.first, KeyClass::Device, &power).unwrap();
        }
        let second = v.invite_and_accept(&oh, v.first, PersonKind::Human);
        let (sh, sk) = v.enrol(&oh, second, KeyClass::Device, &power).unwrap();
        let out = |who| ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: who, how: PutOutHow::Remove });
        let removes_first = v.w.sign(&sh, out(v.first), 0);
        let removes_second = v.w.sign(&oh, out(second), 0);
        let taken = standing_taken(&v.part, &removes_first);
        assert!(taken.contains(&root) && taken.len() == extra_keys + 2, "every key of the root's holder, the kit's too");
        assert_eq!(standing_taken(&v.part, &removes_second), vec![sk]);
        let removal = v.w.sign(&sh, remove_key(&v.part, v.first, root).unwrap(), 0);
        assert_eq!(standing_taken(&v.part, &removal), vec![root]);
        // An end that counted says what it ended.
        let before = v.part.clone();
        fold_act(&mut v.part, &removes_second, &power).unwrap();
        let mut ended = v.part.ended_since(&before);
        ended.sort();
        assert_eq!(ended, vec![Ended::Key(sk), Ended::Person(second)]);
    }
}

#[test]
fn t23_the_first_owner_keys_binding_ends_our_hosts_word_and_the_first_admission_never_changes() {
    let (mut v, hh) = start_b();
    let host = v.w.ks.public(&hh).unwrap();
    let first = v.part.first_admission().expect("the rooting admitted the first person");
    assert_eq!((first.root, first.person), (host, v.first));
    let before = v.part.clone();
    first_owner_key_on_host(&mut v, &hh);
    assert!(v.part.ended_since(&before).contains(&Ended::HostWordForOwning));
    // Keys come and go; the proof of the first seal is the act and the root of the rooting, as written.
    assert_eq!(v.part.first_admission(), Some(first));
    assert_eq!(Vault::first_commit().part.first_admission(), None, "with no root there is no signed admission");
}

#[test]
fn an_erasure_of_a_person_reaches_their_row_their_invitation_and_every_key_they_held() {
    let (mut v, oh, _) = start_a();
    let power = v.with_power();
    let member = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let (h1, k1) = v.enrol(&oh, member, KeyClass::Device, &power).unwrap();
    let h = v.handed();
    let (_, k2) = v.enrol(&h1, member, KeyClass::Device, &h).unwrap();
    v.fold(&h1, remove_key(&v.part, member, k1).unwrap(), &h).unwrap();
    let reach = erasure_reach(&v.store.snapshot(), &v.part, &member);
    assert_eq!(reach.person, member);
    assert_eq!(reach.rows.len(), 2, "the person's row and the invitation that named them");
    let mut keys = reach.keys.clone();
    keys.sort();
    let mut want = vec![k1, k2];
    want.sort();
    assert_eq!(keys, want, "a removed key is reached too");
    assert_eq!(erasure_reach(&v.store.snapshot(), &v.part, &v.first).rows.len(), 1);
}

// ---------------------------------------------------------------------------------------------
// Old fixes kept as properties
// ---------------------------------------------------------------------------------------------

#[test]
fn the_list_of_invitations_shows_exactly_those_that_wait_and_have_not_run_out() {
    let mut v = Vault::first_commit();
    let mut made = Vec::new();
    for (at, lasts) in [(10, 1_000), (10, 1_000), (10, 50)] {
        let nonce = v.w.next_nonce();
        let d = invite(&v.part, v.first, PersonKind::Human, "someone", machine("here"), Moment(at), lasts, nonce, false).unwrap();
        made.push(d.invitation.id);
        apply(&mut v.wh, d.batch(None, place()).unwrap()).unwrap();
    }
    apply(&mut v.wh, withdraw(&v.store.snapshot(), &made[1], place()).unwrap()).unwrap();
    // At 100 the third is past its end and `tick` has not run it out yet: it is not shown.
    let shown: Vec<_> = invitation::waiting(&v.store.snapshot(), Moment(100)).into_iter().map(|i| i.id).collect();
    assert_eq!(shown, vec![made[0]]);
    let mut early: Vec<_> = invitation::waiting(&v.store.snapshot(), Moment(20)).into_iter().map(|i| i.id).collect();
    early.sort();
    let mut want = vec![made[0], made[2]];
    want.sort();
    assert_eq!(early, want);
}

#[test]
fn the_first_persons_row_is_the_same_bytes_on_every_machine() {
    // No clock, no random number and no machine id enters it: the same values give the same batch.
    let agent = PersonId::of(&[b"seeded agent"]);
    let one = first_person(agent, PersonKind::Agent, "the assistant", place());
    assert_eq!(one, first_person(agent, PersonKind::Agent, "the assistant", place()));
    assert_ne!(one, first_person(agent, PersonKind::Human, "the assistant", place()));
    // Committed on two machines, each under its own stamp: the stored row's kind, place and body
    // are the same bytes. Only the stamp differs, and the stamp is the machine's.
    let stored = |name: &str| {
        use core_rows::store::{RowKey, View};
        let (store, mut wh) = Store::open_in_memory();
        let stamp = Stamp { machine: machine(name), ..stamp() };
        wh.apply(Change::from_batch(first_person(agent, PersonKind::Agent, "the assistant", place()), &stamp)).unwrap();
        let snapshot = store.snapshot();
        let row = snapshot.get(&RowKey::by_id(core_rows::memory::TABLE_ENTITY, agent.0)).expect("the row is stored");
        (row.kind.clone(), row.place.clone(), row.body.clone(), row.stamp.clone())
    };
    let (here, there) = (stored("here"), stored("there"));
    assert_eq!((&here.0, &here.1, &here.2), (&there.0, &there.1, &there.2));
    assert_ne!(here.3, there.3);
}

/// PE15: a passkey reset is judged on the signer's live owner proof as it stands in the commit
/// that removes the person's passkeys. People's share is the judgement over the part; that the
/// removals land all or none in one commit is the Gate's commit door.
#[test]
fn a_passkey_reset_is_judged_on_the_signers_live_proof_in_the_commit_that_removes_them() {
    let (mut v, oh, rh) = start_a();
    let h = v.as_owner();
    let (p1h, p1) = v.enrol(&oh, v.first, KeyClass::Passkey, &h).unwrap();
    let (_, p2) = v.enrol(&oh, v.first, KeyClass::Passkey, &h).unwrap();
    let reset = reset_passkeys(&v.part, v.first).unwrap();
    assert_eq!(reset.len(), 2, "one removal for each passkey, and for no other key");
    // The reset is ONE commit: every removal counts, or the part stays as it was.
    let commit = |part: &PeoplePart, acts: &[SignedAct]| -> Result<PeoplePart, Refusal> {
        let mut next = part.clone();
        acts.iter().try_for_each(|act| fold_act(&mut next, act, &h))?;
        Ok(next)
    };
    // A passkey cannot carry it: it removes no key but itself (PE-10), so the commit is refused
    // whole, in either order of the two removals, and both passkeys stay.
    let mut by_passkey: Vec<SignedAct> = reset.iter().map(|d| v.w.sign(&p1h, d.clone(), 0)).collect();
    assert!(commit(&v.part, &by_passkey).is_err());
    by_passkey.reverse();
    assert!(commit(&v.part, &by_passkey).is_err());
    assert_eq!((v.part.person_of_key(&p1), v.part.person_of_key(&p2)), (Some(v.first), Some(v.first)));
    // A device key that was removed meanwhile carries nothing: the proof is judged at the reset.
    let mut after_removal = v.part.clone();
    let device = v.w.ks.public(&oh).unwrap();
    let removal = v.w.sign_kit_on(&rh, remove_key(&v.part, v.first, device).unwrap(), vec![], 0);
    fold_act(&mut after_removal, &removal, &h).unwrap();
    for d in &reset {
        assert_eq!(word(fold_act(&mut after_removal, &v.w.sign(&oh, d.clone(), 0), &h)), words::NO_VOUCHER);
    }
    // The owner's live device key resets both in one commit.
    let by_device: Vec<SignedAct> = reset.iter().map(|d| v.w.sign(&oh, d.clone(), 0)).collect();
    v.part = commit(&v.part, &by_device).unwrap();
    assert_eq!((v.part.person_of_key(&p1), v.part.person_of_key(&p2)), (None, None));
    assert!(reset_passkeys(&v.part, v.first).unwrap().is_empty());
}

#[test]
fn pe_13_a_key_our_host_holds_is_nobodys() {
    let (mut v, hh) = start_b();
    let host = v.w.ks.public(&hh).unwrap();
    let h = v.as_owner();
    // While the account still vouches, our host could enrol a key and the key binds itself. Its
    // OWN key is refused at the enrolment, so it never binds itself as the first Owner's key.
    let enrol_itself = ActDraft::of(KIND_KEY_ENROLLED, &KeyEnrolment { person: v.first, key: host, class: KeyClass::Device, possession: None });
    assert_eq!(word(v.fold(&hh, enrol_itself, &h)), words::HOST_ALONE);
    let bind_itself = ActDraft::of(KIND_HUMAN_BINDING, &HumanBinding { person: v.first, key: host });
    assert_eq!(word(v.fold(&hh, bind_itself, &h)), words::KEY_NOT_LIVE);
    // Nor is it the owner's recovery root, or the kit's second key.
    let (dh, _) = first_owner_key_on_host(&mut v, &hh);
    let poss = v.w.possession(&hh, v.first, KeyClass::RecoveryRoot);
    let as_root = ActDraft::of(KIND_RECOVERY_ROOT_SET, &RecoveryRootSet { person: v.first, root: host, possession: Some(poss), anchor: v.w.key().1 });
    assert_eq!(word(v.fold(&dh, as_root, &h)), words::HOST_ALONE);
    let (xh, xk) = v.w.key();
    let xposs = v.w.possession(&xh, v.first, KeyClass::RecoveryRoot);
    let as_anchor = ActDraft::of(KIND_RECOVERY_ROOT_SET, &RecoveryRootSet { person: v.first, root: xk, possession: Some(xposs), anchor: host });
    assert_eq!(word(v.fold(&dh, as_anchor, &h)), words::HOST_ALONE);
    assert_eq!(v.part.person_of_key(&host), None);
}
