//! The mend of card T23 after its fourth reading: the one call that hands a machine's word takes
//! the Gate's WHOLE map of proved ends, and People picks the actor's put-outs from it.

use super::*;

/// The fourth reading's sequence: the accept B; an act A the machine signs for the member, written
/// after B; a put-out P of her, written after B. P had not seen A, so A is nobody's, whether a
/// machine met A or P first. The caller hands the map as the Gate holds it (every proved end of
/// People's, a removed key and another person's put-out among them) and filters nothing. With the
/// call that took a list the caller filtered, an empty list gave [hers, nobody's].
#[test]
fn t23_the_whole_map_of_proved_ends_gives_one_answer_in_both_arrival_orders() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    let another = PersonId::of(&[b"another person"]);
    let put_out_of = |person| ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person, how: PutOutHow::Remove });
    let hers = v.act_for(&hh, member, vec![accept.id()]);
    let put_out = v.w.sign_after(&hh, put_out_of(member), vec![accept.id()], 30);
    let anothers = v.w.sign_after(&hh, put_out_of(another), vec![accept.id()], 30);
    let ancestry = Ancestry::of([&accept, &hers, &put_out, &anothers]);
    let not_hers = BTreeMap::from([(anothers.id(), vec![Ended::Key(hers.body.signer), Ended::Person(another)])]);
    let mut whole = not_hers.clone();
    whole.insert(put_out.id(), vec![Ended::Person(member)]);
    // Met the act first: the part has not folded the put-out, and the Gate holds it proved.
    let met_the_act_first = v.part.clone();
    let power = v.with_power();
    fold_act(&mut v.part, &put_out, &power).unwrap();
    let answer = |part: &PeoplePart, ends| {
        let seen = SignerSeen::of(part, &hers.body, &ancestry).signing_people_in(Some(machine("here")), hers.id(), ends);
        whom_signer_proves(part, &v.rooting, &seen).map(|p| p.person)
    };
    assert_eq!([&met_the_act_first, &v.part].map(|part| answer(part, &whole)), [None, None], "one answer in both orders: the act is nobody's");
    // An end that is not a put-out of HERS reaches no act of hers; a vault with no proved end
    // hands its empty map.
    assert_eq!(answer(&met_the_act_first, &not_hers), Some(member));
    assert_eq!(answer(&met_the_act_first, &BTreeMap::new()), Some(member));
}

/// Two proved put-outs of one person, of one moment (two Owners): People keeps both, so a key of
/// hers is not held for an act that had seen EITHER of them, whichever the fold met first.
#[test]
fn t23_two_proved_put_outs_of_one_moment_are_both_kept_in_either_order() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    let h = v.handed();
    let (kh, key) = v.enrol(&hh, member, KeyClass::Device, &h).unwrap();
    let bound = v.fold(&kh, bind_own_key(&v.part, member, key).unwrap(), &h).unwrap();
    let put_out_of = |person| ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person, how: PutOutHow::Remove });
    let (first, second) = (v.w.sign_after(&hh, put_out_of(member), vec![bound.id()], 40), v.w.sign_after(&hh, put_out_of(member), vec![accept.id()], 40));
    let ancestry = Ancestry::of([&accept, &bound, &first, &second]);
    let power = v.with_power();
    for order in [[&first, &second], [&second, &first]] {
        let mut part = v.part.clone();
        for end in order {
            fold_proved_end(&mut part, end, &power, &ancestry).unwrap();
        }
        assert_eq!(part.erased_by(&member).len(), 2);
        for end in order {
            assert!(!part.held_a_key(&member, |act| *act == bound.id() || *act == end.id()), "an act that had seen one put-out");
        }
        assert!(part.held_a_key(&member, |act| *act == bound.id()), "an act that had seen neither");
    }
}
