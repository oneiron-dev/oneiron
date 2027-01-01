use super::*;

fn owners_role_to(person: PersonId) -> ActDraft {
    ActDraft { kind: act_kinds::GIVE, payload: give_of(Holder::person(person), Some(roles::OWNER), &[]) }
}

#[test]
fn t23_an_owner_is_made_of_a_key_holder_in_either_order_beside_the_keys_removal() {
    use core_people::keys::{bind_own_key, enrol_key, remove_key};
    let (mut v, member, _) = hosted_with_a_member_by_account();
    let (host, device) = (v.host, v.ks.generate());
    let key = v.ks.public(&device).expect("the key was just made");
    let message = possession_message(Some(VaultId::of(&[VAULT])), member, key, KeyClass::Device);
    let possession = v.ks.sign(&device, PURPOSE_KEY_POSSESSION, &message).unwrap();
    let held = core_people::Handed {
        power: core_people::Power::Holds, ..core_people::Handed::new(v.rooting, Moment(0))
    };
    let enrol = enrol_key(&v.people, member, key, KeyClass::Device, Some(possession)).unwrap();
    v.people_act(host, enrol, &held);
    v.people_act(device, bind_own_key(&v.people, member, key).unwrap(), &held);
    // The give and removal share the binding as their parent.
    let at_the_binding = v.tip.clone();
    let made = v.sign_draft(&host, owners_role_to(member));
    v.tip = at_the_binding;
    let before_the_removal = v.people.clone();
    v.people_act(device, remove_key(&v.people, member, key).unwrap(), &held);
    let other = PersonId::of(&[b"another person"]);
    let (late, keyless) = (v.sign_draft(&host, owners_role_to(member)), v.sign_draft(&host, owners_role_to(other)));
    let proved = core_people::SignerProves { person: v.first, by: core_people::ProvedBy::FirstOwnerSignIn };
    let first_owner = SignerProves::of(Some(proved), || panic!("the proof is present"));
    let fold_on = |people: &PeoplePart, act: &SignedAct| {
        let (history, chain, mut part) = (v.ancestry.ancestors(&act.id()), no_chain(), v.part.clone());
        let handed = Handed { people, role_table: &v.table, chain: &chain, history: &history, rooting: v.rooting };
        (fold_act_proved(&mut part, act, &first_owner, &handed).map_err(|r| r.word), part)
    };
    let (give_first, removal_first) = (fold_on(&before_the_removal, &made), fold_on(&v.people, &made));
    assert_eq!(give_first, removal_first, "one answer and one state in both orders of folding");
    assert_eq!((give_first.0, crate::judge::owners(&give_first.1, &v.people).len()), (Ok(()), 2));
    assert_eq!(fold_on(&v.people, &late).0, Err(words::OWNER_KEY_REQUIRED));
    let mut people = v.people.clone();
    people.admit(other, PersonKind::Human);
    let (refused, part) = fold_on(&people, &keyless);
    assert_eq!((refused, &part), (Err(words::OWNER_KEY_REQUIRED), &v.part));
    // A device key remains ineligible for an Owner removal without an explicit People proof.
    assert_eq!(before_the_removal.key_record(&key).map(|r| r.owner_grade), Some(false));
    let firsts = crate::judge::owner_grant_of(v.first, &v.part, &v.people).expect("the first Owner's Grant");
    let by_her_key = SignedAct::sign(ActDraft::of(act_kinds::TAKE_BACK, &TakeBack { grant: firsts }).body(Some(VaultId::of(&[VAULT])), key, 99, vec![made.id()], Moment(10)), &v.ks, &device).expect("her key signs");
    let (history, chain, mut part) = (v.ancestry.ancestors(&made.id()).into_iter().chain([made.id()]).collect(), no_chain(), give_first.1.clone());
    let handed = Handed { people: &before_the_removal, role_table: &v.table, chain: &chain, history: &history, rooting: v.rooting };
    assert_eq!(fold_act_handed(&mut part, &by_her_key, &handed).map_err(|r| r.word), Err(words::OWNER_KEY_REQUIRED));
    assert_eq!(part, give_first.1);
}
