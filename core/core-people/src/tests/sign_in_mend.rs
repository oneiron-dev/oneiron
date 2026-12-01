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
    v.fold(&hh, remove(member), &power).unwrap();
    assert_eq!(v.part.account_of(&member), None, "the bound account ends with the put-out");
    // Back in with no new accept and no new yes for an account (the signed admission knows no
    // move from out to in today; the part's own `admit` is the value that lets a person back in).
    v.part.admit(member, PersonKind::Human);
    assert!(v.part.is_in(&member));
    let hers = v.act_for(&hh, member, vec![accept.id()]);
    assert_eq!(proves(&v, &hers, &Ancestry::of([&accept, &hers]), Some(machine("here"))), None);
}

#[test]
fn t23_a_put_out_reaches_an_act_made_for_the_person_that_had_not_seen_it() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    // On another machine the member is put out. The machine that signs people in had not seen it
    // and signs an act for her; the fold meets her act first, the put-out held proved by the Gate.
    let hers = v.act_for(&hh, member, vec![accept.id()]);
    let put_out = v.w.sign_after(&hh, remove(member), vec![accept.id()], 30);
    let after = v.act_for(&hh, member, vec![put_out.id()]);
    let ancestry = Ancestry::of([&accept, &hers, &put_out, &after]);
    let ends = [put_out.id()];
    let answer = |act: &SignedAct, ends| {
        let seen = SignerSeen::of(&v.part, &act.body, &ancestry).signing_people_in(Some(machine("here"))).put_out_by(ends);
        whom_signer_proves(&v.part, &v.rooting, &seen).map(|p| p.person)
    };
    assert_eq!(answer(&hers, &[]), Some(member), "with no put-out proved her act is hers");
    assert_eq!(answer(&hers, &ends), None, "the put-out reaches the act that had not seen it");
    // An act written after the put-out is judged where the put-out is folded: she is out there.
    assert_eq!(answer(&after, &ends), Some(member));
    let power = v.with_power();
    fold_act(&mut v.part, &put_out, &power).unwrap();
    assert_eq!(proves(&v, &after, &ancestry, Some(machine("here"))), None);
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
