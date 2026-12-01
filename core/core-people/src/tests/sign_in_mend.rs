//! The mend of card T23 after its second reading: each test proves one door the reading found open.

use super::*;

fn remove(person: PersonId) -> ActDraft {
    ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person, how: PutOutHow::Remove })
}

#[test]
fn t23_put_out_and_admitted_again_the_machines_word_proves_nobody() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    let power = v.with_power();
    let put_out = v.fold(&hh, remove(member), &power).unwrap();
    assert_eq!(v.part.account_of(&member), None, "the bound account ends with the put-out");
    // Back in with no new accept and no new yes for an account (the signed admission knows no
    // move from out to in today; the part's own `admit` is the value that lets a person back in).
    v.part.admit(member, PersonKind::Human);
    assert!(v.part.is_in(&member));
    // An act written after she is back in: it had seen the accept and the put-out.
    let hers = v.act_for(&hh, member, vec![accept.id(), put_out.id()]);
    assert_eq!(proves(&v, &hers, &Ancestry::of([&accept, &put_out, &hers]), Some(machine("here"))), None);
}

/// Card T2, the relation the right way round: a proved put-out reaches every act IT had not seen
/// (an act of its moment, an act written after it) and leaves an act it had seen with the person.
/// The answer for each act is one, whichever of the act and the put-out a machine met first.
#[test]
fn t23_a_put_out_reaches_an_act_made_for_the_person_that_had_not_seen_it() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    // The machine that signs people in signs an act for her. The Owner, who had seen it, puts her
    // out. Of the same moment, on a machine that had not seen the put-out, a second act for her;
    // and a third written after the put-out.
    let seen_by_the_end = v.act_for(&hh, member, vec![accept.id()]);
    let put_out = v.w.sign_after(&hh, remove(member), vec![seen_by_the_end.id()], 30);
    let same_moment = v.act_for(&hh, member, vec![accept.id()]);
    let after = v.act_for(&hh, member, vec![put_out.id()]);
    let ancestry = Ancestry::of([&accept, &seen_by_the_end, &put_out, &same_moment, &after]);
    let (none, ends) = (BTreeMap::new(), BTreeMap::from([(put_out.id(), vec![Ended::Person(member)])]));
    let answer = |act: &SignedAct, ends| {
        let seen = SignerSeen::of(&v.part, &act.body, &ancestry).signing_people_in(Some(machine("here")), act.id(), ends);
        whom_signer_proves(&v.part, &v.rooting, &seen).map(|p| p.person)
    };
    for act in [&seen_by_the_end, &same_moment, &after] {
        assert_eq!(answer(act, &none), Some(member), "with no put-out proved the act is hers");
    }
    assert_eq!(answer(&seen_by_the_end, &ends), Some(member), "the put-out had seen this act: it stays hers");
    assert_eq!(answer(&same_moment, &ends), None, "the put-out reaches the act of its moment");
    assert_eq!(answer(&after, &ends), None, "and every act written after it");
    // Folded, the put-out gives the same answer for an act written after it.
    let power = v.with_power();
    fold_act(&mut v.part, &put_out, &power).unwrap();
    assert_eq!(proves(&v, &after, &ancestry, Some(machine("here"))), None);
}

/// The third reading's sequence: the accept B; an act A the machine signs for the member, written
/// after B; a put-out P of her, written after B. P had not seen A, so A is nobody's, whether a
/// machine met A or P first. The one call hands the machine WITH the act and the proved put-outs:
/// a fold that named the machine alone gave A to her when it met A first.
#[test]
fn t23_an_act_and_a_put_out_of_one_moment_give_one_answer_in_both_arrival_orders() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    let hers = v.act_for(&hh, member, vec![accept.id()]);
    let put_out = v.w.sign_after(&hh, remove(member), vec![accept.id()], 30);
    let ancestry = Ancestry::of([&accept, &hers, &put_out]);
    let ends = BTreeMap::from([(put_out.id(), vec![Ended::Person(member)])]);
    // Met the act first: the part has not folded the put-out, and the Gate holds it proved.
    let met_the_act_first = v.part.clone();
    let power = v.with_power();
    fold_act(&mut v.part, &put_out, &power).unwrap();
    let answers = [&met_the_act_first, &v.part].map(|part| {
        let seen = SignerSeen::of(part, &hers.body, &ancestry).signing_people_in(Some(machine("here")), hers.id(), &ends);
        whom_signer_proves(part, &v.rooting, &seen).map(|p| p.person)
    });
    assert_eq!(answers, [None, None], "one answer in both orders: the act is nobody's");
}

/// Card T2, "only a new give that has the end among its ancestors starts the power again": a
/// put-out the binding of the account had itself seen ended an earlier standing, not this one.
#[test]
fn t23_a_put_out_the_binding_had_seen_does_not_end_the_new_binding() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let person = account_accept(&v, id).1.person;
    let earlier = v.w.sign_after(&hh, remove(person), vec![], 15);
    v.w.after = vec![earlier.id()];
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    let hers = v.act_for(&hh, member, vec![accept.id()]);
    let ancestry = Ancestry::of([&earlier, &accept, &hers]);
    let ends = BTreeMap::from([(earlier.id(), vec![Ended::Person(person)])]);
    let seen = SignerSeen::of(&v.part, &hers.body, &ancestry).signing_people_in(Some(machine("here")), hers.id(), &ends);
    assert_eq!(whom_signer_proves(&v.part, &v.rooting, &seen).map(|p| p.person), Some(member));
}

/// Card T23, "an invitation to be an Owner asks for a key", People's fact for it: whether a person
/// held a key of their own as an act knew it. A removal the act had not seen changes nothing, in
/// whichever order the fold meets the two; a removal the act had seen ends the key for it.
#[test]
fn t23_a_key_held_as_an_act_knew_it_is_one_answer_beside_the_keys_removal() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, _) = v.accept_with_account(&hh, id, &here).unwrap();
    assert!(!v.part.held_a_key(&member, |_| true), "she holds no key yet");
    let h = v.handed();
    let (kh, key) = v.enrol(&hh, member, KeyClass::Device, &h).unwrap();
    assert!(!v.part.held_a_key(&member, |_| true), "a key our host enrolled is not hers before her own binding (PE-6)");
    let bound = v.fold(&kh, bind_own_key(&v.part, member, key).unwrap(), &h).unwrap();
    let before_the_removal = v.part.clone();
    let removed = v.fold(&kh, remove_key(&v.part, member, key).unwrap(), &h).unwrap();
    // An act that had seen the binding and not the removal, on a part that has folded the removal
    // and on one that has not.
    let saw_the_binding = |act: &core_vault::ActId| *act == bound.id();
    for part in [&before_the_removal, &v.part] {
        assert!(part.held_a_key(&member, saw_the_binding));
        assert!(!part.held_a_key(&member, |_| false), "an act that had not seen the binding");
    }
    assert!(!v.part.held_a_key(&member, |act| *act == bound.id() || *act == removed.id()), "an act that had seen the removal");
    assert!(!v.part.held_a_key(&v.first, |_| true), "a key is its own person's");
}

/// The same fact beside a put-out: a removal of her key and a put-out of her, of one moment. An act
/// that had seen the put-out and not the removal knows her as out: she held no key for it, whichever
/// of the two ends the roster kept for the key.
#[test]
fn t23_a_key_is_not_held_for_an_act_that_had_seen_the_persons_put_out() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, _) = v.accept_with_account(&hh, id, &here).unwrap();
    let h = v.handed();
    let (kh, key) = v.enrol(&hh, member, KeyClass::Device, &h).unwrap();
    let bound = v.fold(&kh, bind_own_key(&v.part, member, key).unwrap(), &h).unwrap();
    let put_out = v.w.sign_after(&hh, remove(member), vec![bound.id()], 40);
    let power = v.with_power();
    let mut met_the_put_out_alone = v.part.clone();
    fold_act(&mut met_the_put_out_alone, &put_out, &power).unwrap();
    v.fold(&kh, remove_key(&v.part, member, key).unwrap(), &h).unwrap();
    fold_act(&mut v.part, &put_out, &power).unwrap();
    for part in [&met_the_put_out_alone, &v.part] {
        assert!(!part.held_a_key(&member, |act| *act == bound.id() || *act == put_out.id()));
        assert!(part.held_a_key(&member, |act| *act == bound.id()), "an act that had seen neither end");
    }
}

#[test]
fn t23_a_persons_key_signs_no_act_of_peoples_for_another_actor() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, _) = v.accept_with_account(&hh, id, &here).unwrap();
    let other = v.invite_and_accept(&hh, v.first, PersonKind::Human);
    let h = v.handed();
    let (kh, _) = v.enrol(&hh, other, KeyClass::Device, &h).unwrap();
    // The other member's key signs their own Leave and names the member with the account as its
    // actor: a receipt that reads the frame would name her for an act that is not hers.
    let leave = || ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: other, how: PutOutHow::Leave });
    v.w.actor = Some(member);
    assert_eq!(v.fold(&kh, leave(), &h).err().map(|r| r.word), Some(words::KEY_NOT_BOUND));
    assert!(v.part.is_in(&other));
    // Naming its own person, the key's act is judged as before.
    v.w.actor = Some(other);
    assert_ne!(v.fold(&kh, leave(), &h).err().map(|r| r.word), Some(words::KEY_NOT_BOUND));
}

/// The second reading's sequence, People's side: the first Owner's sign-in and a member's sign-in
/// are both "the machine's word", and they differ in the one fact a rule about owning reads.
#[test]
fn t23_the_two_proofs_by_a_machines_word_are_told_apart_by_owner_grade() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    let hers = v.act_for(&hh, member, vec![accept.id()]);
    let firsts = v.w.sign_after(&hh, ActDraft::of(Name::new("grant.give"), &1u8), vec![accept.id()], 30);
    let ancestry = Ancestry::of([&accept, &hers, &firsts]);
    let (hers, firsts) = (proves(&v, &hers, &ancestry, Some(machine("here"))).unwrap(), proves(&v, &firsts, &ancestry, Some(machine("here"))).unwrap());
    assert_eq!((hers.person, hers.how(), hers.owner_grade()), (member, HowProved::MachineWord, false));
    assert_eq!((firsts.person, firsts.how(), firsts.owner_grade()), (v.first, HowProved::MachineWord, true));
}

/// The invitation's row keeps its signed admission in the act's stored form: an act that names no
/// actor is written with no entry for one, as before the frame could name an actor, and reads back.
#[test]
fn an_invitations_admission_is_stored_with_no_actor_when_it_names_none() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let mut inv = read_invitation(&v.store.snapshot(), &id).unwrap().0;
    let names_an_actor = |stored: &[u8]| stored.windows(5).any(|w| w == b"actor");
    inv.admission = Some(v.w.sign(&hh, ActDraft::of(Name::new("grant.give"), &1u8), 30));
    let stored = core_rows::form::encode(&inv).unwrap();
    assert!(!names_an_actor(&stored));
    assert_eq!(core_rows::form::decode::<Invitation>(&stored).ok(), Some(inv.clone()));
    v.w.actor = Some(v.first);
    inv.admission = Some(v.w.sign(&hh, ActDraft::of(Name::new("grant.give"), &1u8), 30));
    let stored = core_rows::form::encode(&inv).unwrap();
    assert!(names_an_actor(&stored));
    assert_eq!(core_rows::form::decode::<Invitation>(&stored).ok(), Some(inv));
}
