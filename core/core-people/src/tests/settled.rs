//! Tests of the third run on cards T24 and T23 (1 Dec 2026), each a promise of VA-5, PE-6 or
//! the owner's ruling on two Owners: a recovery root names both of its keys; the box's key gives
//! no inviter's yes; an enrolled key that is not bound is among the standing an end takes.

use super::*;
use crate::invitee::{InvitationTerms, InviterAdmission, PURPOSE_INVITER_ADMISSION, co_signer};

// Guards against the box key co-signing invitation terms as the inviter.
#[test]
fn the_box_key_alone_gives_no_inviters_yes_as_an_inner_signer() {
    let (v, oh, rh) = start_a();
    let root = v.w.ks.public(&rh).unwrap();
    let invitation = InvitationId::of(&[b"an invitation"]);
    let terms = InvitationTerms {
        vault: Some(v.w.vault),
        invitation,
        person: PersonId::of(&[b"invitee"]),
        kind: PersonKind::Human,
        inviter: v.first,
        machine: machine("here"),
        ends_at: Moment(1_000),
        secret: crate::invitee::secret_commitment(&invitation, &[3; 32]),
        invitee_key: None,
    };
    let admission = |v: &Vault, by: &KeyHandle| {
        let signature = v.w.ks.sign(by, PURPOSE_INVITER_ADMISSION, &terms.message()).unwrap();
        InviterAdmission { terms: terms.clone(), key: v.w.ks.public(by).unwrap(), signature }
    };
    let by_device = admission(&v, &oh);
    assert!(by_device.verifies() && co_signer(&v.part, &v.rooting, &by_device).is_ok(), "the inviter's device key gives the yes");
    let by_box = admission(&v, &rh);
    assert!(by_box.verifies(), "the box signature verifies");
    assert_eq!(v.part.person_of_key(&root), Some(v.first), "the box key is bound to the inviter");
    assert_eq!(word(co_signer(&v.part, &v.rooting, &by_box)), words::BOX_OPENS_A_HOLD_ONLY);
}

// Guards against one key signing both kit signatures alone.
#[test]
fn a_recovery_root_names_a_distinct_kit_anchor_from_its_authority_key() {
    let (mut v, oh, _) = start_a();
    let h = v.as_owner();
    let (xh, xk) = v.w.key();
    let poss = v.w.possession(&xh, v.first, KeyClass::RecoveryRoot);
    let twice = ActDraft::of(KIND_RECOVERY_ROOT_SET, &RecoveryRootSet { person: v.first, root: xk, possession: Some(poss.clone()), anchor: xk });
    assert_eq!(word(v.fold(&oh, twice, &h)), words::BAD_PAYLOAD);
    let (_, anchor) = v.w.key();
    let good = ActDraft::of(KIND_RECOVERY_ROOT_SET, &RecoveryRootSet { person: v.first, root: xk, possession: Some(poss), anchor });
    v.fold(&oh, good, &h).unwrap();
    assert_eq!((v.part.recovery_root_of(&v.first), v.part.kit_anchor_of(&v.first)), (Some(xk), Some(anchor)));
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

// Guards against the box's key alone, with no second signature, proving the Owner as the printed kit.
#[test]
fn the_kit_proves_its_owner_as_a_caller_only_with_both_signatures() {
    let (mut v, hh) = start_b();
    let (_, rh) = first_owner_key_on_host(&mut v, &hh);
    let root = v.w.ks.public(&rh).unwrap();
    let ch = challenge(60);
    let signature = v.w.ks.sign(&rh, PURPOSE_CALLER_PROOF, &ch.message()).unwrap();
    let second = v.w.ks.sign(&v.w.kits[&root], PURPOSE_KIT_CALLER, &ch.message()).unwrap();
    let kit = prove(&v.part, &v.rooting, &ch, &Presented::Kit { key: root, signature: signature.clone(), second }).unwrap();
    assert_eq!((kit.person, kit.strength, kit.owner_grade), (v.first, Strength::Key, true));
    let alone = Presented::Kit { key: root, signature: signature.clone(), second: signature };
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &alone)), words::BAD_PROOF);
}
