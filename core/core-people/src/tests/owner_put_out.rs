//! A put-out of an Owner is an owning act: it counts only from an owner key, as PE-11 has it for
//! an Owner's key. Each test proves that promise at one door of the fold: a key that is no owner
//! key, the word of a machine that signs people in, and both arrival orders.

use super::sign_in::hosted_with_account_invitation;
use super::*;
use core_vault::Ancestry;

fn remove(person: PersonId) -> ActDraft {
    ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person, how: PutOutHow::Remove })
}

/// A vault of start A with a second Owner `bob`, who holds an owner key, and a member `dana`, who
/// holds a device key that is no owner key.
struct TwoOwners {
    v: Vault,
    /// The first Owner's key and recovery root.
    oh: KeyHandle,
    rh: KeyHandle,
    bob: (PersonId, KeyHandle),
    dana: (PersonId, KeyHandle),
}

fn two_owners_and_a_member() -> TwoOwners {
    let (mut v, oh, rh) = start_a();
    let bob = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let (bh, bk) = v.enrol(&oh, bob, KeyClass::Device, &Handed { power: Power::Holds, ..v.as_owner() }).unwrap();
    assert!(v.part.key_record(&bk).unwrap().owner_grade);
    let dana = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let (dh, dk) = v.enrol(&oh, dana, KeyClass::Device, &v.with_power()).unwrap();
    assert!(!v.part.key_record(&dk).unwrap().owner_grade);
    TwoOwners { v, oh, rh, bob: (bob, bh), dana: (dana, dh) }
}

/// What the Gate hands for a removal of an Owner by a signer who holds the power to remove: an
/// Admin or a Deputy of the default role table holds it.
fn removing_an_owner(v: &Vault) -> Handed {
    Handed { power: Power::Holds, ..v.as_owner() }
}

#[test]
fn a_put_out_of_an_owner_by_a_key_that_is_no_owner_key_counts_for_nothing() {
    let TwoOwners { mut v, oh, rh, bob: (bob, _), dana: (dana, dh) } = two_owners_and_a_member();
    let h = removing_an_owner(&v);
    let before = v.part.clone();
    // A member's device key, with the power to remove.
    assert_eq!(word(v.fold(&dh, remove(bob), &h)), words::NOT_AN_OWNER_KEY);
    // Her passkey, and an Owner's own passkey (PE-10: a limited key carries no owning act).
    let (dp, _) = v.enrol(&dh, dana, KeyClass::Passkey, &v.handed()).unwrap();
    let (op, _) = v.enrol(&oh, v.first, KeyClass::Passkey, &v.as_owner()).unwrap();
    let with_passkeys = v.part.clone();
    assert_eq!(word(v.fold(&dp, remove(bob), &h)), words::NOT_AN_OWNER_KEY);
    assert_eq!(word(v.fold(&op, remove(bob), &h)), words::NOT_AN_OWNER_KEY);
    assert!(v.part.is_in(&bob) && v.part == with_passkeys, "a refused put-out leaves the part as it was");
    assert!(before.is_in(&bob));
    // The rule does not reach a member: the same key of hers removes one, as before.
    let carol = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    v.fold(&dh, remove(carol), &v.with_power()).unwrap();
    assert!(!v.part.is_in(&carol));
    // An Owner's printed kit signs as an owner key, and an Owner's owner key puts bob out.
    let by_kit = v.w.sign_kit_on(&rh, remove(bob), vec![], 0);
    fold_act(&mut v.part.clone(), &by_kit, &h).unwrap();
    v.fold(&oh, remove(bob), &h).unwrap();
    assert!(!v.part.is_in(&bob));
}

/// At People's edge (one part, each act folded with the values handed for it; the Gate's arrival
/// orders, each end proved on its own branch, are run in the Gate's own tests): the put-out P of
/// the Owner bob by dana's key, and of the same moment the first Owner's put-out Q of dana. P is
/// refused with the rule's own word whichever the fold meets first, also where its signer is out
/// by then. One part in both orders, and bob is in.
#[test]
fn at_peoples_edge_a_put_out_of_an_owner_by_no_owner_key_is_refused_before_and_after_its_signers_put_out() {
    let TwoOwners { mut v, oh, bob: (bob, _), dana: (dana, dh), .. } = two_owners_and_a_member();
    let (about_bob, about_dana) = (removing_an_owner(&v), v.with_power());
    let p = (v.w.sign(&dh, remove(bob), 5), about_bob);
    let q = (v.w.sign(&oh, remove(dana), 5), about_dana);
    let folded = [[&p, &q], [&q, &p]].map(|order| {
        let mut part = v.part.clone();
        let words: Vec<_> = order.iter().map(|(act, h)| fold_act(&mut part, act, h).err().map(|r| r.word)).collect();
        (part, words)
    });
    assert_eq!(folded[0].1, [Some(words::NOT_AN_OWNER_KEY), None], "P first, then Q");
    assert_eq!(folded[1].1, [None, Some(words::NOT_AN_OWNER_KEY)], "Q first, then P");
    assert_eq!(folded[0].0, folded[1].0);
    assert!(folded[0].0.is_in(&bob) && !folded[0].0.is_in(&dana));
}

/// A proved end that LANDS (the second reading's second line): the signer of a removal picks its
/// parents, so the removal of dana is proved where she is a member and lands where she is an Owner.
/// `fold_proved_end` judges that one rule again with Grant's answers of the landing: by a key of no
/// owner grade, and by a former Owner's old key, the removal counts for nothing and the part is as
/// it was; with the strictest values nothing is asked, as before. An Owner's own removal lands,
/// also beside the removal of the key that signed it, in either order with one part (card T2: the
/// grade is read of the roster's record, whatever the key's state).
#[test]
fn a_proved_removal_lands_on_an_owner_only_when_an_owner_signed_it_with_an_owner_key() {
    let TwoOwners { mut v, oh, bob: (bob, bh), dana: (dana, dh), .. } = two_owners_and_a_member();
    let erin = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let (eh, _) = v.enrol(&oh, erin, KeyClass::Device, &v.with_power()).unwrap();
    // Proved on its own branch, where dana is a member: erin's key holds the power to remove.
    let by_no_owner_key = v.w.sign(&eh, remove(dana), 5);
    fold_act(&mut v.part.clone(), &by_no_owner_key, &v.with_power()).expect("proved where dana is a member");
    let by_bob = v.w.sign(&bh, remove(dana), 5);
    let ancestry = Ancestry::of([&by_no_owner_key, &by_bob]);
    // It lands where dana is an Owner (Grant's answer of the landing, handed in).
    let lands_on_an_owner = Handed { person_is_owner: true, ..v.handed() };
    let before = v.part.clone();
    assert_eq!(word(fold_proved_end(&mut v.part, &by_no_owner_key, &lands_on_an_owner, &ancestry)), words::NOT_AN_OWNER_KEY);
    let former = Handed { signer_is_owner: Some(false), ..lands_on_an_owner };
    assert_eq!(word(fold_proved_end(&mut v.part, &by_bob, &former, &ancestry)), words::NOT_AN_OWNER_KEY);
    assert!(v.part == before && v.part.is_in(&dana), "a refused landing leaves the part as it was");
    // The strictest values ask nothing: the end lands as it was proved.
    fold_proved_end(&mut v.part.clone(), &by_no_owner_key, &v.handed(), &ancestry).unwrap();
    // Her own leave is no removal: it lands.
    let leave = v.w.sign(&dh, ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: dana, how: PutOutHow::Leave }), 5);
    fold_proved_end(&mut v.part.clone(), &leave, &lands_on_an_owner, &ancestry).unwrap();
    // An Owner's removal of the Owner bob, beside bob's removal of the key that signed it.
    let ok = v.w.ks.public(&oh).unwrap();
    let out = v.w.sign(&oh, remove(bob), 5);
    let key_gone = v.w.sign(&bh, remove_key(&v.part, v.first, ok).unwrap(), 5);
    let ancestry = Ancestry::of([&out, &key_gone]);
    let by_an_owner = Handed { signer_is_owner: Some(true), ..lands_on_an_owner };
    let landed = [[&out, &key_gone], [&key_gone, &out]].map(|order| {
        let mut part = v.part.clone();
        for end in order {
            fold_proved_end(&mut part, end, &by_an_owner, &ancestry).unwrap();
        }
        part
    });
    assert_eq!(landed[0], landed[1]);
    assert!(!landed[0].is_in(&bob) && landed[0].person_of_key(&ok).is_none());
}

/// On our host: the word of the machine that signs people in, for a signed-in holder of the power
/// to remove, puts no Owner out. The first Owner's own sign-in does while the vault holds no owner
/// key ("owning rides sign-in"); once it has held one, only the owner key does (PE-7).
#[test]
fn a_sign_in_puts_an_owner_out_only_as_the_first_owner_before_the_vault_held_an_owner_key() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, _) = v.accept_with_account(&hh, id, &here).unwrap();
    // Grant's answers as values: the person put out is an Owner, and not the last one.
    let h = Handed { person_is_owner: true, ..here };
    // The machine signs for the signed-in member, who holds the power to remove.
    v.w.actor = Some(member);
    let for_member = v.w.sign(&hh, remove(v.first), 30);
    v.w.actor = None;
    assert_eq!(word(fold_act(&mut v.part.clone(), &for_member, &h)), words::NOT_AN_OWNER_KEY);
    // The first Owner's own sign-in, before any owner key.
    let for_first = v.w.sign(&hh, remove(member), 30);
    fold_act(&mut v.part.clone(), &for_first, &h).unwrap();
    // The vault has held an owner key: our host's word no longer counts for owning; the key does.
    let (dh, _) = first_owner_key_on_host(&mut v, &hh);
    assert_eq!(word(fold_act(&mut v.part.clone(), &for_first, &h)), words::NOT_AN_OWNER_KEY);
    v.fold(&dh, remove(member), &h).unwrap();
    assert!(!v.part.is_in(&member));
}

/// The twin of the put-out, by an Owner's keys: an Owner who came in as a member holds a key bound
/// when they were no Owner, of no owner grade, which PE-11 does not name. Another person removes a
/// key of an Owner only with an owner key, so the power to remove alone leaves no Owner keyless.
#[test]
fn a_key_of_an_owner_is_removed_by_another_person_only_with_an_owner_key() {
    let TwoOwners { mut v, oh, dana: (_, dh), .. } = two_owners_and_a_member();
    let erin = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let (_, ek) = v.enrol(&oh, erin, KeyClass::Device, &v.with_power()).unwrap();
    assert!(!v.part.key_record(&ek).unwrap().owner_grade);
    let removal = remove_key(&v.part, erin, ek).unwrap();
    // While she is no Owner, the power to remove reaches her key, as before.
    let as_a_member = v.w.sign(&dh, removal.clone(), 5);
    fold_act(&mut v.part.clone(), &as_a_member, &v.with_power()).unwrap();
    // Made an Owner (Grant's answer, handed in): a member's key with that power removes it no more.
    let h = removing_an_owner(&v);
    assert_eq!(word(v.fold(&dh, removal.clone(), &h)), words::NOT_AN_OWNER_KEY);
    assert_eq!(v.part.person_of_key(&ek), Some(erin));
    v.fold(&oh, removal, &h).unwrap();
    assert_eq!(v.part.person_of_key(&ek), None);
}

/// The audit's H4 with the second reading's first line: a key keeps its owner grade when Grant
/// takes its person's role as Owner back. A FORMER Owner made an Admin holds the power to remove
/// and an old key of owner grade; Grant's answer "the signer is no Owner at the act's parents" is
/// handed in, and neither owning act on an Owner counts: not the put-out, not the removal of a key
/// of theirs, not by the former Owner's kit. The same key still removes a member, and an Owner who
/// is one still does both.
#[test]
fn a_former_owner_puts_no_owner_out_and_removes_no_key_of_an_owner_with_the_old_owner_key() {
    let TwoOwners { mut v, oh, rh, bob: (bob, bh), dana: (dana, _) } = two_owners_and_a_member();
    let bk = v.w.ks.public(&bh).unwrap();
    assert!(v.part.key_record(&bk).unwrap().owner_grade, "bob's key was bound as an Owner's and keeps its grade");
    // Grant's answers once bob's role as Owner is taken back and he is an Admin: he holds the power
    // to remove, the first person is an Owner, bob is none.
    let former = Handed { signer_is_owner: Some(false), ..removing_an_owner(&v) };
    let ok = v.w.ks.public(&oh).unwrap();
    let before = v.part.clone();
    assert_eq!(word(v.fold(&bh, remove(v.first), &former)), words::NOT_AN_OWNER_KEY);
    assert_eq!(word(v.fold(&bh, remove_key(&before, v.first, ok).unwrap(), &former)), words::NOT_AN_OWNER_KEY);
    assert!(v.part == before, "a refused owning act leaves the part as it was");
    // The first Owner, were THEY the former Owner: their kit signs as an owner key and counts no more.
    let by_kit = v.w.sign_kit_on(&rh, remove(bob), vec![], 0);
    assert_eq!(word(fold_act(&mut v.part.clone(), &by_kit, &former)), words::NOT_AN_OWNER_KEY);
    // The rule does not reach a member: the former Owner's key removes one, as an Admin's does.
    fold_act(&mut v.part.clone(), &v.w.sign(&bh, remove(dana), 5), &Handed { signer_is_owner: Some(false), ..v.with_power() }).unwrap();
    // An Owner who is one puts the first Owner out, and removes a key of theirs, with the same key.
    let owner = Handed { signer_is_owner: Some(true), ..removing_an_owner(&v) };
    fold_act(&mut v.part.clone(), &v.w.sign(&bh, remove_key(&before, v.first, ok).unwrap(), 5), &owner).unwrap();
    v.fold(&bh, remove(v.first), &owner).unwrap();
    assert!(!v.part.is_in(&v.first));
}

/// Both arrival orders at People's edge: the former Owner's put-out P of an Owner, and of the same
/// moment the Owner's put-out Q of the former Owner. P counts for nothing with the rule's own word
/// whichever the fold meets first, and both orders give one part with the Owner in.
#[test]
fn a_former_owners_put_out_of_an_owner_counts_for_nothing_in_both_arrival_orders() {
    let TwoOwners { mut v, oh, bob: (bob, bh), .. } = two_owners_and_a_member();
    let former = Handed { signer_is_owner: Some(false), ..removing_an_owner(&v) };
    let p = (v.w.sign(&bh, remove(v.first), 5), former);
    let q = (v.w.sign(&oh, remove(bob), 5), v.with_power());
    let folded = [[&p, &q], [&q, &p]].map(|order| {
        let mut part = v.part.clone();
        let words: Vec<_> = order.iter().map(|(act, h)| fold_act(&mut part, act, h).err().map(|r| r.word)).collect();
        (part, words)
    });
    assert_eq!(folded[0].1, [Some(words::NOT_AN_OWNER_KEY), None], "P first: refused by the rule; then Q counts");
    assert_eq!(folded[1].1, [None, Some(words::NOT_AN_OWNER_KEY)], "Q first: P is still refused with the rule's own word");
    assert_eq!(folded[0].0, folded[1].0);
    assert!(folded[0].0.is_in(&v.first) && !folded[0].0.is_in(&bob));
}
