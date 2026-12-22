//! The mend of card T23 after its second reading: each test proves one door the reading found open.

use super::*;

fn remove(person: PersonId) -> ActDraft {
    ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person, how: PutOutHow::Remove })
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
