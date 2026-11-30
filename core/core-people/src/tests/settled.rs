//! Tests of the third run on cards T24 and T23 (1 Dec 2026), each a promise of VA-5, PE-6 or
//! the owner's ruling on two Owners: a recovery root names both of its keys; the box's key gives
//! no inviter's yes; an enrolled key that is not bound is among the standing an end takes.

use super::*;
use crate::invitee::{InvitationTerms, InviterAdmission, PURPOSE_INVITER_ADMISSION, co_signer};

#[test]
fn t24_a_recovery_root_names_both_of_its_keys_or_is_refused() {
    let (mut v, oh, _) = start_a();
    let h = v.as_owner();
    let (xh, xk) = v.w.key();
    let poss = v.w.possession(&xh, v.first, KeyClass::RecoveryRoot);
    // The move refuses a root with its second key missing, or with the authority key named twice.
    assert_eq!(word(set_recovery_root_keys(&v.part, v.first, xk, None, Some(poss.clone()))), words::RECOVERY_ROOT_ONE_KEY);
    assert_eq!(word(set_recovery_root_keys(&v.part, v.first, xk, Some(xk), Some(poss.clone()))), words::RECOVERY_ROOT_ONE_KEY);
    // The fold refuses the same: a payload of one key does not read as the kind's form, and the
    // second key is another key than the authority key.
    let one_key = ActDraft::of(KIND_RECOVERY_ROOT_SET, &(v.first, xk, Some(poss.clone())));
    assert_eq!(word(v.fold(&oh, one_key, &h)), words::BAD_PAYLOAD);
    let twice = ActDraft::of(KIND_RECOVERY_ROOT_SET, &RecoveryRootSet { person: v.first, root: xk, possession: Some(poss.clone()), anchor: xk });
    assert_eq!(word(v.fold(&oh, twice, &h)), words::BAD_PAYLOAD);
    // Replaced with both keys, the new root's key alone is the box's and the old root is out.
    let old_root = v.part.recovery_root_of(&v.first).unwrap();
    let (_, second) = v.w.key();
    v.fold(&oh, set_recovery_root_keys(&v.part, v.first, xk, Some(second), Some(poss)).unwrap(), &h).unwrap();
    assert_eq!((v.part.recovery_root_of(&v.first), v.part.kit_anchor_of(&v.first), v.part.person_of_key(&old_root)), (Some(xk), Some(second), None));
    let alone = v.w.sign(&xh, switch_back_to_sign_in(&v.part), 0);
    assert!(v.part.signed_by_box(&alone.body));
}

#[test]
fn t24_a_root_set_with_one_key_by_the_old_door_has_no_kit_and_only_opens_a_hold() {
    // The one-key door of the verb is refused. The door kept for tests alone (and, until it hands
    // both keys, the Gate's rooting) names a second key that nobody holds: nothing is its kit, and
    // its one key has the box's power alone.
    let mut v = Vault::first_commit();
    let (oh, ok) = v.w.key();
    let (rh, rk) = v.w.key();
    v.rooting = Rooting::SelfHosted { root: ok };
    let poss = v.w.possession(&rh, v.first, KeyClass::RecoveryRoot);
    let h = v.as_owner();
    let rows = std::mem::take(&mut v.part);
    assert_eq!(word(set_recovery_root(&rows, v.first, rk, Some(poss.clone()))), words::RECOVERY_ROOT_ONE_KEY);
    let mut acts = rooting_admissions(&rows);
    acts.push(enrol_key(&rows, v.first, ok, KeyClass::Device, None).unwrap());
    acts.push(set_recovery_root_unheld_anchor_for_tests(&rows, v.first, rk, Some(poss)).unwrap());
    for d in acts {
        v.fold(&oh, d, &h).unwrap();
    }
    assert_eq!(v.part.recovery_root_of(&v.first), Some(rk));
    let (nh, nk) = v.w.key();
    let nposs = v.w.possession(&nh, v.first, KeyClass::Device);
    let enrol = enrol_key(&v.part, v.first, nk, KeyClass::Device, Some(nposs.clone())).unwrap();
    assert_eq!(word(v.fold(&rh, enrol, &h)), words::BOX_OPENS_A_HOLD_ONLY);
    let ch = challenge(50);
    assert!(!prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&rh, &ch)).unwrap().owner_grade);
    let ask = WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession: nposs, remove: vec![] };
    let start = open_hold(&v.part, ask, Moment(0), 10, machine("here")).unwrap();
    v.fold(&rh, start.act, &Handed { recovery_wait: Some(10), ..h }).unwrap();
}

#[test]
fn t24_the_boxs_key_gives_no_inviters_yes_as_an_inner_signer() {
    let (mut v, oh, rh) = start_a();
    let root = v.w.ks.public(&rh).unwrap();
    let terms = |v: &Vault| InvitationTerms {
        vault: Some(v.w.vault),
        invitation: InvitationId::of(&[b"an invitation"]),
        person: PersonId::of(&[b"invitee"]),
        kind: PersonKind::Human,
        inviter: v.first,
        machine: machine("here"),
        ends_at: Moment(1_000),
        secret: crate::invitee::secret_commitment(&InvitationId::of(&[b"an invitation"]), &[3; 32]),
        invitee_key: None,
    };
    let cosigned = |v: &mut Vault, by: &KeyHandle| {
        let t = terms(v);
        let signature = v.w.ks.sign(by, PURPOSE_INVITER_ADMISSION, &t.message()).unwrap();
        InviterAdmission { terms: t, key: v.w.ks.public(by).unwrap(), signature }
    };
    // The inviter's own device key gives the yes; their recovery root's key, which is bound to
    // them and verifies, gives none: the same rule as for an outer signer, at the invitation's
    // making and in the fold of the accept (both read this one function).
    let by_device = cosigned(&mut v, &oh);
    assert!(by_device.verifies() && co_signer(&v.part, &v.rooting, &by_device).is_ok());
    let by_box = cosigned(&mut v, &rh);
    assert!(by_box.verifies());
    assert_eq!(v.part.person_of_key(&root), Some(v.first));
    assert_eq!(word(co_signer(&v.part, &v.rooting, &by_box)), words::BOX_OPENS_A_HOLD_ONLY);
}

#[test]
fn t2_an_end_of_a_person_takes_their_enrolled_keys_that_are_not_bound_too() {
    // On our host a member's key is enrolled on our host's word and binds later (PE-6). Putting
    // the member out ends that key as well, so Vault's guard of the root's holder must see it.
    let (mut v, hh) = start_b();
    let member = v.invite_and_accept(&hh, v.first, PersonKind::Human);
    let h = v.handed();
    let (bh, bound) = v.enrol(&hh, member, KeyClass::Device, &h).unwrap();
    v.fold(&bh, bind_own_key(&v.part, member, bound).unwrap(), &h).unwrap();
    let (_, enrolled) = v.enrol(&hh, member, KeyClass::Device, &h).unwrap();
    assert_eq!(v.part.keys_of(&member), vec![bound], "only one of the two speaks for her");
    let out = v.w.sign(&bh, ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: member, how: PutOutHow::Leave }), 0);
    let mut taken = standing_taken(&v.part, &out);
    taken.sort();
    let mut both = vec![bound, enrolled];
    both.sort();
    assert_eq!(taken, both);
    // What the end is seen to have taken once it counted is the same set.
    let before = v.part.clone();
    fold_act(&mut v.part, &out, &h).unwrap();
    let ended: Vec<PublicKey> = v.part.ended_since(&before).into_iter().filter_map(|e| if let Ended::Key(k) = e { Some(k) } else { None }).collect();
    assert_eq!(ended.len(), 2);
    assert!(ended.iter().all(|k| taken.contains(k)));
}

#[test]
fn t23_a_holder_does_not_accept_an_invitation_that_asks_for_its_invitees_proof() {
    // An invitation made by a link asks for a key of the invitee's own. The older door, where a
    // holder accepts for the invitee, would admit them with no proof at all: it refuses.
    let (mut v, oh, _) = start_a();
    let args = crate::invitee::LinkInvite {
        inviter: v.first,
        kind: PersonKind::Human,
        label: "someone".into(),
        machine: machine("here"),
        now: Moment(10),
        lasts: 1_000,
        nonce: [9; 32],
        secret: [3; 32],
        invitee_key: None,
        vault: Some(v.w.vault),
    };
    let d = crate::invitee::invite_by_link(&v.part, args).unwrap();
    let id = d.invitation.id;
    let terms = d.terms.clone().expect("a rooted vault's invitation has terms to co-sign");
    let cosign = (v.w.ks.public(&oh).unwrap(), v.w.ks.sign(&oh, PURPOSE_INVITER_ADMISSION, &terms.message()).unwrap());
    apply(&mut v.wh, d.batch(&v.part, &v.rooting, Some(cosign), place()).unwrap()).unwrap();
    assert_eq!(word(accept(&v.store.snapshot(), &id, machine("here"), Moment(20), place())), words::NOT_THE_INVITEE);
    assert_eq!(read_invitation(&v.store.snapshot(), &id).unwrap().0.state, InvitationState::Waiting);
}

#[test]
fn t24_the_kit_as_a_caller_proves_its_owner_and_the_boxs_key_alone_does_not() {
    let (mut v, hh) = start_b();
    let (_, rh) = first_owner_key_on_host(&mut v, &hh);
    let root = v.w.ks.public(&rh).unwrap();
    let ch = challenge(60);
    let sign = |v: &Vault, by: &KeyHandle, purpose, ch: &Challenge| v.w.ks.sign(by, purpose, &ch.message()).unwrap();
    let signature = sign(&v, &rh, PURPOSE_CALLER_PROOF, &ch);
    let second = sign(&v, &v.w.kits[&root], PURPOSE_KIT_CALLER, &ch);
    // Both signatures over this challenge: the kit, owner-grade, as strong as a key.
    let kit = prove(&v.part, &v.rooting, &ch, &Presented::Kit { key: root, signature: signature.clone(), second: second.clone() }).unwrap();
    assert_eq!((kit.person, kit.strength, kit.owner_grade), (v.first, Strength::Key, true));
    // The authority key's signature twice, a second signature for another challenge, or the
    // second key's signature under the purpose of an act: each is the box at best, and refused.
    let again = Presented::Kit { key: root, signature: signature.clone(), second: signature.clone() };
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &again)), words::BAD_PROOF);
    let other = challenge(61);
    let stale = Presented::Kit { key: root, signature: signature.clone(), second: sign(&v, &v.w.kits[&root], PURPOSE_KIT_CALLER, &other) };
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &stale)), words::BAD_PROOF);
    let of_an_act = Presented::Kit { key: root, signature: signature.clone(), second: sign(&v, &v.w.kits[&root], PURPOSE_KIT_SECOND, &ch) };
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &of_an_act)), words::BAD_PROOF);
    // A key that is no recovery root presents no kit.
    let (dh, dk) = v.w.key();
    let not_a_root = Presented::Kit { key: dk, signature: sign(&v, &dh, PURPOSE_CALLER_PROOF, &ch), second };
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &not_a_root)), words::KEY_NOT_BOUND);
    // One signature by the authority key is what the box released: use only, never owning.
    let boxed = prove(&v.part, &v.rooting, &ch, &Presented::Key { key: root, signature }).unwrap();
    assert_eq!((boxed.strength, boxed.owner_grade), (Strength::HostWord, false));
}

/// Every order of `acts` in which each act comes after the acts it must follow (`after`: pairs of
/// indexes, the first before the second).
fn orders(n: usize, after: &[(usize, usize)]) -> Vec<Vec<usize>> {
    fn go(n: usize, after: &[(usize, usize)], so_far: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if so_far.len() == n {
            out.push(so_far.clone());
            return;
        }
        for i in 0..n {
            let ready = after.iter().all(|(first, then)| *then != i || so_far.contains(first));
            if !so_far.contains(&i) && ready {
                so_far.push(i);
                go(n, after, so_far, out);
                so_far.pop();
            }
        }
    }
    let mut out = Vec::new();
    go(n, after, &mut Vec::new(), &mut out);
    out
}

#[test]
fn t24_two_machines_that_fold_the_requests_and_the_end_in_any_order_hold_the_same_part() {
    use core_vault::Ancestry;
    let (mut v, hh) = start_b();
    let (dh, rh) = first_owner_key_on_host(&mut v, &hh);
    let power = v.as_owner();
    let (_, spare) = v.enrol(&dh, v.first, KeyClass::Device, &power).unwrap();
    let (nh, nk) = v.w.key();
    let possession = v.w.possession(&nh, v.first, KeyClass::Device);
    let ask = WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession, remove: vec![spare] };
    let start = open_hold(&v.part, ask, Moment(0), 1_000, machine("here")).unwrap();
    let h = Handed { signer_machine: Some(machine("here")), recovery_wait: Some(1_000), ..v.as_owner() };
    let held = v.w.sign(&rh, start.act, 0);
    fold_act(&mut v.part, &held, &h).unwrap();
    let hold = held.id();
    let (mh, _) = v.w.key();
    let sign_on = |w: &mut World, by: &KeyHandle, d: ActDraft, parents: Vec<core_vault::ActId>, at: u64| {
        w.seq += 1;
        let signer = w.ks.public(by).unwrap();
        SignedAct::sign(d.body(Some(w.vault), signer, w.seq, parents, Moment(at)), &w.ks, by).unwrap()
    };
    let every_order_agrees = |base: &PeoplePart, acts: &[&SignedAct], after: &[(usize, usize)]| -> PeoplePart {
        let ancestry = Ancestry::of([&held].into_iter().chain(acts.iter().copied()));
        let parts: Vec<PeoplePart> = orders(acts.len(), after)
            .into_iter()
            .map(|order| {
                let mut p = base.clone();
                for i in order {
                    fold_act_at(&mut p, acts[i], &h, &ancestry).unwrap_or_else(|e| panic!("every act counts in every order: {e:?}"));
                }
                p
            })
            .collect();
        assert!(parts.len() > 1 && parts.windows(2).all(|w| w[0] == w[1]), "the same part in each of {} orders", parts.len());
        parts[0].clone()
    };
    // Two requests that had not seen the landing (a device, the kit), and the landing's three acts.
    let by_device = sign_on(&mut v.w, &dh, cancel_way_back(&v.part, hold).unwrap(), vec![hold], 300);
    let by_kit = v.w.sign_kit_on(&rh, cancel_way_back(&v.part, hold).unwrap(), vec![hold], 400);
    let mut landing = settle_hold(&v.part, hold, Moment(1_000)).unwrap();
    assert_eq!(landing.len(), 3);
    let end = sign_on(&mut v.w, &mh, landing.remove(0), vec![hold], 1_000);
    let enrol = sign_on(&mut v.w, &mh, landing.remove(0), vec![end.id()], 1_000);
    let removal = sign_on(&mut v.w, &mh, landing.remove(0), vec![end.id()], 1_000);
    let landed = every_order_agrees(&v.part, &[&by_device, &by_kit, &end, &enrol, &removal], &[(2, 3), (2, 4)]);
    assert_eq!((landed.hold(&hold).unwrap().state, landed.person_of_key(&nk), landed.person_of_key(&spare)), (WayBackState::Landed, Some(v.first), None));
    assert!(landed.hold(&hold).unwrap().too_late(&by_device.id()) && landed.hold(&hold).unwrap().too_late(&by_kit.id()));
    // The other end: the settling machine saw the device's request before the end, and cancelled.
    // The kit's request, which it had not seen, changes nothing either way.
    let mut seen = v.part.clone();
    fold_act(&mut seen, &by_device, &h).unwrap();
    let cancelled = sign_on(&mut v.w, &mh, settle_hold(&seen, hold, Moment(500)).unwrap().remove(0), vec![by_device.id()], 500);
    let ended = every_order_agrees(&v.part, &[&by_device, &by_kit, &cancelled], &[(0, 2)]);
    assert_eq!((ended.hold(&hold).unwrap().state, ended.person_of_key(&nk), ended.person_of_key(&spare)), (WayBackState::Cancelled, None, Some(v.first)));
}
